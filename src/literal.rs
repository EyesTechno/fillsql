//! Reads the values that a program prints: JSON, `repr` of Python, `inspect` of Ruby and what Prisma
//! writes. They are alike enough for one reader: `[1, "a", null]`, `(1, 'a', None)`, `[["id", 1]]`.

use crate::value::{is_number, Value};

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    List(Vec<Node>),
    Tuple(Vec<Node>),
    /// The pairs, and the text as it was, because a JSON object is stored as it is.
    Map(Vec<(Node, Node)>, String),
    Text(String),
    Bytes(Vec<u8>),
    /// Anything without quotes: `1`, `None`, `datetime.date(2024, 1, 2)`.
    Bare(String),
}

/// SQLAlchemy cuts long values: `'abc ... (120 characters truncated) ... xyz'`.
const CUT_MARK: &str = " truncated) ...";

/// What stands for a value that the program did not want to print.
const HIDDEN: &[&str] = &["[FILTERED]", "[REDACTED]", "[redacted]", "<REDACTED>"];

/// Reads one value at the start of a text, and returns also what follows it.
pub fn read(text: &str) -> Option<(Node, &str)> {
    let mut reader = Reader { text, at: 0 };
    let node = reader.node(&[])?;
    Some((node, &text[reader.at..]))
}

/// Reads a text that has one value and nothing else.
pub fn read_all(text: &str) -> Option<Node> {
    let (node, rest) = read(text)?;
    rest.trim().is_empty().then_some(node)
}

impl Node {
    pub fn into_value(self) -> Value {
        match self {
            Node::Text(text) if text.contains(CUT_MARK) || HIDDEN.contains(&text.as_str()) => Value::Missing,
            Node::Text(text) => Value::Text(text),
            Node::Bytes(bytes) => Value::Bytes(bytes),
            Node::Bare(text) => bare_value(&text),
            Node::List(nodes) => Value::list(nodes.into_iter().map(Node::into_value).collect()),
            Node::Tuple(nodes) => Value::Tuple(nodes.into_iter().map(Node::into_value).collect()),
            Node::Map(pairs, source) => map_value(&pairs, source),
        }
    }

    pub fn name(&self) -> Option<&str> {
        match self {
            Node::Text(text) | Node::Bare(text) => Some(text),
            _ => None,
        }
    }

    /// The text of a key.
    pub fn into_name(self) -> Option<String> {
        match self {
            Node::Text(text) | Node::Bare(text) => Some(text),
            _ => None,
        }
    }
}

/// Is it a number or one of the words of JSON?
pub fn is_plain(text: &str) -> bool {
    is_number(text) || ["null", "true", "false", "undefined"].contains(&text)
}

fn bare_value(text: &str) -> Value {
    match text {
        "null" | "None" | "nil" | "NULL" | "undefined" => return Value::Null,
        "true" | "True" => return Value::boolean(true),
        "false" | "False" => return Value::boolean(false),
        number if is_number(number) => return Value::Bare(number.to_string()),
        _ => {}
    }
    // Python 2 writes `10L`.
    if let Some(number) = text.strip_suffix('L').filter(|number| is_number(number)) {
        return Value::Bare(number.to_string());
    }
    match text.split_once('(') {
        Some((class, inside)) => python_object(class, inside.trim_end_matches(')')),
        // Prisma writes dates without quotes. A `<` or `…` is a description of a value, not the value.
        None if text.starts_with(|letter: char| letter.is_ascii_digit()) && !text.contains(['<', '…']) => {
            Value::Text(text.to_string())
        }
        None => Value::Missing,
    }
}

/// `datetime.datetime(2024, 1, 2, 10, 30)`, `Decimal('1.50')` or `UUID('...')`.
fn python_object(class: &str, inside: &str) -> Value {
    let quoted = || read_all(inside).and_then(|node| if let Node::Text(text) = node { Some(text) } else { None });
    match class {
        "Decimal" => quoted().map_or(Value::Missing, |number| Value::guess(&number)),
        "UUID" => quoted().map_or(Value::Missing, Value::Text),
        "datetime.date" | "datetime.datetime" => python_date(inside).map_or(Value::Missing, Value::Text),
        _ => Value::Missing,
    }
}

/// `2024, 1, 2, 10, 30, 5, 120` is `2024-01-02 10:30:05.000120`. Of the time zones, only UTC is understood.
fn python_date(inside: &str) -> Option<String> {
    let (numbers, zone) = match inside.split_once(", tzinfo=") {
        Some((numbers, zone)) if zone.to_ascii_lowercase().contains("utc") && !zone.contains("delta") => {
            (numbers, "+00")
        }
        Some(_) => return None,
        None => (inside, ""),
    };
    let numbers: Option<Vec<u32>> = numbers.split(',').map(|number| number.trim().parse().ok()).collect();
    let numbers = numbers.filter(|numbers| (3..=7).contains(&numbers.len()))?;
    let date = format!("{:04}-{:02}-{:02}", numbers[0], numbers[1], numbers[2]);
    let part = |index: usize| numbers.get(index).copied().unwrap_or(0);
    Some(match numbers.len() {
        3 => date,
        7 => format!("{date} {:02}:{:02}:{:02}.{:06}{zone}", part(3), part(4), part(5), part(6)),
        _ => format!("{date} {:02}:{:02}:{:02}{zone}", part(3), part(4), part(5)),
    })
}

fn map_value(pairs: &[(Node, Node)], source: String) -> Value {
    // Ruby writes a hash as `{"a"=>1}`, which no database reads.
    let is_ruby = source.contains("\"=>") || source.contains("\" => ");
    let is_json = !is_ruby && source.trim_start_matches(['{', ' ', '\n']).starts_with(['"', '}']);
    if let Some(bytes) = node_buffer(pairs) {
        return Value::Bytes(bytes);
    }
    match php_object(pairs) {
        Some(date) => Value::Text(date),
        None if is_json => Value::Text(source),
        None => Value::Missing,
    }
}

/// A `DateTime` of PHP: `{"date":"2024-01-02 03:04:05.000000","timezone_type":3,"timezone":"UTC"}`.
fn php_object(pairs: &[(Node, Node)]) -> Option<String> {
    let [(date, Node::Text(value)), (zone, _), _] = pairs else {
        return None;
    };
    let is_date = date.name() == Some("date") && zone.name() == Some("timezone_type");
    is_date.then(|| php_date(value)).flatten()
}

/// Laravel sends `2024-01-02 03:04:05.0 UTC (+00:00)` to the database as `2024-01-02 03:04:05`.
pub fn php_date(text: &str) -> Option<String> {
    let date = text.get(.."2024-01-02 03:04:05".len())?;
    let is_date = date.chars().all(|letter| letter.is_ascii_digit() || "-: ".contains(letter));
    is_date.then(|| date.to_string())
}

/// A `Buffer` of Node.js: `{"type":"Buffer","data":[1,2]}`.
fn node_buffer(pairs: &[(Node, Node)]) -> Option<Vec<u8>> {
    let [(_, Node::Text(kind)), (_, Node::List(numbers))] = pairs else {
        return None;
    };
    let byte = |node: &Node| if let Node::Bare(number) = node { number.parse().ok() } else { None };
    (kind == "Buffer").then(|| numbers.iter().map(byte).collect()).flatten()
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Reader<'a> {
    /// `ends` are the marks that end a value without quotes.
    fn node(&mut self, ends: &[char]) -> Option<Node> {
        self.skip_spaces();
        let rest = self.rest();
        match rest.chars().next()? {
            '[' => self.list(']').map(Node::List),
            '(' => self.list(')').map(Node::Tuple),
            '{' => self.map(),
            '\'' | '"' => self.joined().map(Node::Text),
            // Python 2: `u'abc'`.
            'u' if rest[1..].starts_with(['\'', '"']) => {
                self.at += 1;
                self.quoted().map(Node::Text)
            }
            'b' if rest[1..].starts_with(['\'', '"']) => {
                self.at += 1;
                // Python writes each byte that is not a letter as \x00, so each character is one byte.
                let text = self.quoted()?;
                text.chars().map(|letter| u8::try_from(letter as u32).ok()).collect::<Option<_>>().map(Node::Bytes)
            }
            _ => self.bare(ends).map(Node::Bare),
        }
    }

    fn list(&mut self, end: char) -> Option<Vec<Node>> {
        self.at += 1;
        let mut nodes = Vec::new();
        while !self.takes(end) {
            nodes.push(self.node(&[',', end])?);
            if !self.takes(',') && !self.rest().starts_with(end) {
                return None;
            }
        }
        Some(nodes)
    }

    fn map(&mut self) -> Option<Node> {
        let start = self.at;
        self.at += 1;
        let mut pairs = Vec::new();
        while !self.takes('}') {
            let key = self.node(&[':', '='])?;
            if !self.takes(':') && !(self.takes('=') && self.takes('>')) {
                return None;
            }
            pairs.push((key, self.node(&[',', '}'])?));
            if !self.takes(',') && !self.rest().starts_with('}') {
                return None;
            }
        }
        Some(Node::Map(pairs, self.text[start..self.at].to_string()))
    }

    /// Node.js writes a text with line breaks as `'one\n' +` and `'two'` in the next line.
    fn joined(&mut self) -> Option<String> {
        let mut text = self.quoted()?;
        loop {
            let end = self.at;
            if !self.takes('+') || !self.rest().starts_with(['\'', '"']) {
                self.at = end;
                return Some(text);
            }
            text += &self.quoted()?;
        }
    }

    fn quoted(&mut self) -> Option<String> {
        let mut letters = self.rest().char_indices();
        let (_, quote) = letters.next()?;
        let mut text = String::new();
        while let Some((at, letter)) = letters.next() {
            if letter == quote {
                self.at += at + 1;
                return Some(text);
            }
            if letter != '\\' {
                text.push(letter);
                continue;
            }
            let (escape_at, escape) = letters.next()?;
            let (letter, length) = unescaped(escape, &self.rest()[escape_at + escape.len_utf8()..])?;
            text.extend(letter);
            for _ in 0..length {
                letters.next();
            }
        }
        None
    }

    /// Up to a mark that is not inside brackets: `datetime.date(2024, 1, 2)` is one value.
    fn bare(&mut self, ends: &[char]) -> Option<String> {
        let mut depth = 0;
        let rest = self.rest();
        let end = rest.find(|letter: char| {
            if depth == 0 && ends.contains(&letter) {
                return true;
            }
            match letter {
                '(' | '[' | '<' => depth += 1,
                ')' | ']' | '>' => depth -= 1,
                _ => {}
            }
            false
        });
        let word = rest[..end.unwrap_or(rest.len())].trim_end();
        self.at += word.len();
        (!word.is_empty()).then(|| word.to_string())
    }

    fn takes(&mut self, mark: char) -> bool {
        self.skip_spaces();
        let is_next = self.rest().starts_with(mark);
        if is_next {
            self.at += mark.len_utf8();
        }
        self.skip_spaces();
        is_next
    }

    fn skip_spaces(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start().len();
    }

    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }
}

/// The character of `\n` or `\u00e9`, and how many letters after the first one it takes.
fn unescaped(escape: char, rest: &str) -> Option<(Option<char>, usize)> {
    let simple = |letter: char| Some((Some(letter), 0));
    match escape {
        'n' => simple('\n'),
        't' => simple('\t'),
        'r' => simple('\r'),
        'b' => simple('\u{8}'),
        'f' => simple('\u{c}'),
        'e' => simple('\u{1b}'),
        'a' => simple('\u{7}'),
        'v' => simple('\u{b}'),
        '0' => simple('\0'),
        'x' => hexadecimal(rest, 2),
        'U' => hexadecimal(rest, 8),
        'u' if rest.starts_with('{') => {
            let (digits, _) = rest[1..].split_once('}')?;
            let (letter, length) = hexadecimal(digits, digits.len())?;
            Some((letter, length + 2))
        }
        'u' => surrogate_pair(rest).or_else(|| hexadecimal(rest, 4)),
        other => simple(other),
    }
}

fn hexadecimal(text: &str, length: usize) -> Option<(Option<char>, usize)> {
    let code = u32::from_str_radix(text.get(..length)?, 16).ok()?;
    Some((char::from_u32(code), length))
}

/// JSON writes an emoji as two halves: `\ud83d\ude00`.
fn surrogate_pair(rest: &str) -> Option<(Option<char>, usize)> {
    let high = u32::from_str_radix(rest.get(..4)?, 16).ok()?;
    let low = u32::from_str_radix(rest.get(4..)?.strip_prefix("\\u")?.get(..4)?, 16).ok()?;
    let is_pair = (0xD800..0xDC00).contains(&high) && (0xDC00..0xE000).contains(&low);
    is_pair.then(|| (char::from_u32(0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00)), 10))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(text: &str) -> Vec<Value> {
        match read_all(text).unwrap().into_value() {
            Value::List(values) | Value::Tuple(values) => values,
            other => vec![other],
        }
    }

    fn text(text: &str) -> Value {
        Value::Text(text.to_string())
    }

    fn bare(text: &str) -> Value {
        Value::Bare(text.to_string())
    }

    #[test]
    fn reads_json() {
        let expected = [bare("1"), text("a\"b"), Value::Null, bare("TRUE"), text("{\"k\":[1]}")];
        assert_eq!(values(r#"[1,"a\"b",null,true,{"k":[1]}]"#), expected);
        assert_eq!(values(r#"["\ud83d\ude00\u00e9"]"#), [text("😀é")]);
        assert_eq!(values(r#"[{"type":"Buffer","data":[222,173]}]"#), [Value::Bytes(vec![222, 173])]);
    }

    #[test]
    fn joins_a_text_that_goes_on_in_the_next_line() {
        assert_eq!(values("[ 'one\\n' +\n    'two', 3 ]"), [text("one\ntwo"), bare("3")]);
        assert_eq!(read("'one' +"), Some((Node::Text("one".to_string()), " +")));
    }

    #[test]
    fn reads_python() {
        assert_eq!(values("('it\\'s', \"it's\", None, True)"), [text("it's"), text("it's"), Value::Null, bare("TRUE")]);
        assert_eq!(values("(1,)"), [bare("1")]);
        assert_eq!(values("(u'a', 10L)"), [text("a"), bare("10")]);
        assert_eq!(values("(b'\\x00a', Decimal('1.50'))"), [Value::Bytes(vec![0, 97]), bare("1.50")]);
        let dates = "(datetime.date(2024, 1, 2), datetime.datetime(2024, 1, 2, 10, 30, 5, 120))";
        assert_eq!(values(dates), [text("2024-01-02"), text("2024-01-02 10:30:05.000120")]);
        let known_zone = "(datetime.datetime(2024, 1, 2, 3, 4, tzinfo=datetime.timezone.utc),)";
        assert_eq!(values(known_zone), [text("2024-01-02 03:04:00+00")]);
        assert_eq!(values("(datetime.datetime(2024, 1, 2, 3, 4, tzinfo=X()),)"), [Value::Missing]);
    }

    #[test]
    fn a_value_that_is_cut_or_described_is_missing() {
        let cut = "('ab ... (12 characters truncated) ... yz', <memory at 0x7f>, '[FILTERED]')";
        assert_eq!(values(cut), [Value::Missing, Value::Missing, Value::Missing]);
    }

    #[test]
    fn reads_the_dates_of_prisma() {
        assert_eq!(values("[2024-01-02 10:30:05 UTC,5]"), [text("2024-01-02 10:30:05 UTC"), bare("5")]);
    }
}
