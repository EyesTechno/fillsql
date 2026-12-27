use crate::value::Values;

#[derive(Debug, PartialEq)]
pub enum Piece<'a> {
    Text(&'a str),
    /// A `?`: the place for the value with this position, counted from 0.
    Position(usize),
    /// A `$1`: the same, but the statement says which position.
    Number(usize),
    Name(&'a str),
}

/// How the places for the values are written.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Style {
    /// `?`
    Question,
    /// `?1`, which the drivers of SQLite have
    NumberedQuestion,
    /// `%s`
    Percent,
    /// `$1`
    Dollar,
    /// `:1`
    Colon,
    /// `:a1`, which Rails writes for Oracle
    ColonLetter,
    /// `@0`, for SQL Server. TypeORM counts from 0 and Ecto from 1
    At,
    /// `:name` or `@name`
    Named,
    /// `%(name)s`
    PercentNamed,
}

impl Style {
    /// The drivers of Python look for `%s` and `%%` also in the texts of the statement.
    fn is_percent(self) -> bool {
        matches!(self, Style::Percent | Style::PercentNamed)
    }
}

const ORDERED_STYLES: [Style; 7] = [
    Style::Dollar,
    Style::NumberedQuestion,
    Style::Question,
    Style::Percent,
    Style::Colon,
    Style::ColonLetter,
    Style::At,
];

const FIRST_WORDS: &[&str] = &[
    "select", "insert", "update", "delete", "with", "merge", "replace", "create", "alter", "drop", "truncate", "call",
    "exec", "execute", "explain", "values", "upsert", "declare", "set",
];

/// What can come after `CREATE`, `ALTER` or `DROP`. `Create user` is more often a message than a statement.
const OBJECTS: &[&str] = &[
    "table",
    "index",
    "view",
    "schema",
    "database",
    "sequence",
    "type",
    "function",
    "procedure",
    "trigger",
    "extension",
    "temporary",
    "temp",
    "unique",
    "materialized",
    "or",
];

/// Words that start a line in the middle of a statement.
const INNER_WORDS: &[&str] = &[
    "from",
    "where",
    "window",
    "values",
    "set",
    "and",
    "or",
    "inner",
    "left",
    "right",
    "full",
    "cross",
    "join",
    "on",
    "order",
    "group",
    "having",
    "limit",
    "offset",
    "fetch",
    "union",
    "returning",
    "into",
    "using",
    "when",
    "as",
    "for",
    "not",
    "in",
    "exists",
    "output",
    "intersect",
    "except",
    "then",
    "else",
    "end",
    "case",
];

/// The same, but a sentence can start with them too, so they count only in a line with spaces before it.
const INDENTED_WORDS: &[&str] = &[
    "add",
    "asc",
    "between",
    "collate",
    "desc",
    "distinct",
    "do",
    "ilike",
    "is",
    "lateral",
    "like",
    "natural",
    "over",
    "partition",
    "top",
    "window",
];

/// `|| b` or `= c` in a line with spaces before it.
const INDENTED_OPERATORS: &[&str] = &["||", "::", "->", "#>", "+ ", "- ", "= ", "<", ">", "!="];

pub fn looks_like_sql(text: &str) -> bool {
    let start = text.trim_start().trim_start_matches(['(', '{', ' ']);
    start.starts_with("/*") || starts_with_word(start, FIRST_WORDS)
}

/// The statement without the `-- comments` in the lines before it.
pub fn without_first_comments(sql: &str) -> &str {
    let mut rest = sql.trim_start();
    while rest.starts_with("--") {
        rest = rest.split_once('\n').map_or("", |(_, after)| after.trim_start());
    }
    rest
}

/// Can this line, after an empty one, still be part of the statement?
pub fn continues_after_gap(sql: &str, line: &str) -> bool {
    let is_open = sql.matches('(').count() > sql.matches(')').count();
    without_first_comments(sql).is_empty() || is_open || starts_with_inner_word(line)
}

/// Is this line part of the statement of the line before it?
pub fn continues_sql(line: &str) -> bool {
    is_indented(line) && !is_of_runtime(line) || is_piece_of_sql(line)
}

pub fn is_indented(line: &str) -> bool {
    line.starts_with([' ', '\t']) && !line.trim().is_empty()
}

/// Does this line look like SQL by itself, wherever it is?
pub fn is_piece_of_sql(line: &str) -> bool {
    let text = line.trim_start();
    let has_mark = text.starts_with(['(', ')', ',']) && !is_of_runtime(line) || text.starts_with("-- ");
    has_mark || starts_with_inner_word(text) || looks_like_sql(text) || is_indented_piece(line)
}

fn is_indented_piece(line: &str) -> bool {
    let text = line.trim_start();
    let has_operator = INDENTED_OPERATORS.iter().any(|operator| text.starts_with(operator));
    is_indented(line) && (has_operator || (starts_with_word(text, INDENTED_WORDS) && !is_sentence(text)))
}

/// Did the language write this line, and not the logger? `    at Query.run (/app/query.js:50:12)`, which is not
/// `AT TIME ZONE 'UTC'`, or `    (ecto 3.13.3) lib/ecto/repo.ex:19: Ecto.Repo.all/3`.
fn is_of_runtime(line: &str) -> bool {
    let line = line.trim_start();
    let place = line.strip_prefix("at ");
    let is_elixir = line.starts_with('(') && [".ex:", ".erl:"].iter().any(|file| line.contains(file));
    is_elixir || is_node_warning(line) || place.is_some_and(|place| !starts_with_word(place, &["time"]))
}

/// Node.js writes its own warnings in the log, whatever logger the program has: `(node:5196) Warning: ...`, and then
/// ``(Use `node --trace-warnings ...` to show where the warning was created)``.
fn is_node_warning(line: &str) -> bool {
    line.starts_with("(node:") || line.starts_with("(Use `")
}

pub fn starts_with_inner_word(text: &str) -> bool {
    starts_with_word(text.trim_start(), INNER_WORDS) && !is_sentence(text)
}

/// `And then I saw this` is not SQL: people write between the logs that they paste. `And id = 2` is.
fn is_sentence(text: &str) -> bool {
    starts_like_a_sentence(text) && !text.contains(['=', '<', '>', '?', '"', '`'])
}

fn starts_like_a_sentence(text: &str) -> bool {
    let mut letters = text.trim_start().chars();
    letters.next().is_some_and(char::is_uppercase) && letters.next().is_some_and(char::is_lowercase)
}

/// `Update finished` and `Call to undefined function f()` are messages of a program. `Update t set a = 1` is not.
pub fn is_message(text: &str) -> bool {
    if !starts_like_a_sentence(text) {
        return false;
    }
    let text = text.trim_start();
    let (first, rest) = text.split_at(word_length(text));
    let is_next = |words: &[&str]| starts_with_word(rest.trim_start(), words);
    let has_word = |word: &str| rest.split_whitespace().any(|other| other.eq_ignore_ascii_case(word));
    !match first.to_ascii_lowercase().as_str() {
        "insert" => is_next(&["into", "ignore"]),
        "merge" | "replace" => is_next(&["into"]),
        "delete" => is_next(&["from"]),
        "truncate" => is_next(&["table"]),
        "create" | "alter" | "drop" => is_next(OBJECTS),
        "update" => has_word("set"),
        "with" => has_word("as"),
        "set" => rest.contains('='),
        "execute" => rest.contains('@'),
        "call" => {
            let name = rest.trim_start();
            name[word_length(name)..].starts_with(['(', '.'])
        }
        _ => true,
    }
}

fn starts_with_word(text: &str, words: &[&str]) -> bool {
    let end = text.find(|letter: char| !letter.is_alphanumeric() && letter != '_').unwrap_or(text.len());
    words.iter().any(|word| text[..end].eq_ignore_ascii_case(word))
}

/// Cuts a statement at the places for its values. A `?` in a text, a name or a comment is not one.
pub fn split<'a>(sql: &'a str, values: &Values) -> Vec<Piece<'a>> {
    match values {
        Values::Named(named) => {
            let is_known = |name: &str| named.iter().any(|(known, _)| known == name);
            let style = if sql.contains("%(") { Style::PercentNamed } else { Style::Named };
            Splitter::new(sql, style).split(&is_known)
        }
        Values::Ordered(_) => ORDERED_STYLES
            .iter()
            .map(|style| split_ordered(sql, *style))
            .find(|pieces| count_places(pieces) > 0)
            .unwrap_or_else(|| vec![Piece::Text(sql)]),
        Values::InPlace => vec![Piece::Text(sql)],
    }
}

fn split_ordered(sql: &str, style: Style) -> Vec<Piece<'_>> {
    let mut pieces = Splitter::new(sql, style).split(&|_| false);
    let is_counted_from_1 = style == Style::At && !pieces.contains(&Piece::Number(0));
    if is_counted_from_1 {
        for piece in &mut pieces {
            if let Piece::Number(number) = piece {
                *number -= 1;
            }
        }
    }
    pieces
}

/// Can the second statement be the first one with values in its places?
pub fn has_same_text(with_places: &str, filled: &str) -> bool {
    let pieces = split(with_places, &Values::Ordered(Vec::new()));
    if matches!(pieces[..], [Piece::Text(_)]) {
        return with_places == filled;
    }
    let mut rest = filled;
    for (index, piece) in pieces.iter().enumerate() {
        let Piece::Text(text) = piece else {
            continue;
        };
        let found = if index == 0 { rest.starts_with(text).then_some(0) } else { rest.find(text) };
        let Some(at) = found else {
            return false;
        };
        let is_last = index + 1 == pieces.len();
        rest = if is_last && rest.ends_with(text) { "" } else { &rest[at + text.len()..] };
    }
    let ends_with_place = pieces.last().is_some_and(|piece| !matches!(piece, Piece::Text(_)));
    rest.is_empty() || ends_with_place
}

/// Is there a `%s` that is not in a text, such as the one of `LIKE '%some%'`?
pub fn has_percent_place(sql: &str) -> bool {
    let mut at = 0;
    while at < sql.len() {
        let rest = &sql[at..];
        if rest.starts_with("%s") {
            return true;
        }
        at += quoted_length(rest).unwrap_or_else(|| plain_length(rest));
    }
    false
}

/// `SELECT \"id\"` or `SELECT \*`. No statement has a `\` outside its texts, names and comments.
pub fn has_loose_backslash(sql: &str) -> bool {
    let mut at = 0;
    while at < sql.len() {
        let rest = &sql[at..];
        if rest.starts_with('\\') {
            return true;
        }
        at += quoted_length(rest).unwrap_or_else(|| plain_length(rest));
    }
    false
}

/// How many values a statement needs if its places have names: `:name` or `%(name)s`. `@name` can be a variable.
pub fn count_names(sql: &str) -> usize {
    let mut names = Vec::new();
    let mut at = 0;
    while at < sql.len() {
        let (before, rest) = sql.split_at(at);
        let length = quoted_length(rest).unwrap_or_else(|| plain_length(rest));
        // `a[1:n]` and `data:name` have no place.
        let can_be_place = !before.ends_with(|letter: char| letter.is_alphanumeric() || "_])\"".contains(letter));
        let name = match rest.strip_prefix(':') {
            Some(after) if can_be_place => &after[..word_length(after)],
            _ => rest.strip_prefix("%(").and_then(|after| after.split_once(")s")).map_or("", |(name, _)| name),
        };
        if name.starts_with(char::is_alphabetic) && !names.contains(&name) {
            names.push(name);
        }
        at += length;
    }
    names.len()
}

/// How many values a statement with `?`, `%s` or `$1` needs.
pub fn places_of(sql: &str) -> usize {
    count_places(&split(sql, &Values::Ordered(Vec::new())))
}

pub fn count_places(pieces: &[Piece]) -> usize {
    let positions = pieces.iter().filter_map(|piece| match piece {
        Piece::Position(position) | Piece::Number(position) => Some(position + 1),
        _ => None,
    });
    positions.max().unwrap_or(0)
}

pub fn has_numbers(pieces: &[Piece]) -> bool {
    pieces.iter().any(|piece| matches!(piece, Piece::Number(_)))
}

struct Splitter<'a> {
    sql: &'a str,
    style: Style,
    pieces: Vec<Piece<'a>>,
    /// Where the text that is not in `pieces` yet starts.
    text_start: usize,
    next_position: usize,
}

impl<'a> Splitter<'a> {
    fn new(sql: &'a str, style: Style) -> Self {
        Splitter { sql, style, pieces: Vec::new(), text_start: 0, next_position: 0 }
    }

    fn split(mut self, is_known: &dyn Fn(&str) -> bool) -> Vec<Piece<'a>> {
        let mut at = 0;
        while at < self.sql.len() {
            let rest = &self.sql[at..];
            if let Some(length) = quoted_length(rest).filter(|_| !self.style.is_percent()) {
                at += length;
            } else if let Some(length) = escaped_mark_length(rest, self.style) {
                // `??` and `%%` are how a driver is told to send one `?` or `%`: the second one stays.
                self.cut(at, at + 1);
                at += length;
            } else if let Some((length, piece)) = self.place(at, is_known) {
                self.cut(at, at + length);
                self.pieces.push(piece);
                at += length;
            } else {
                at += plain_length(rest);
            }
        }
        self.cut(self.sql.len(), self.sql.len());
        self.pieces
    }

    /// Keeps the text before `end` and leaves out what is between `end` and `next`.
    fn cut(&mut self, end: usize, next: usize) {
        if self.text_start < end {
            self.pieces.push(Piece::Text(&self.sql[self.text_start..end]));
        }
        self.text_start = next;
    }

    fn place(&mut self, at: usize, is_known: &dyn Fn(&str) -> bool) -> Option<(usize, Piece<'a>)> {
        let (before, rest) = self.sql.split_at(at);
        match self.style {
            Style::NumberedQuestion => numbered_place(rest, "?", 1),
            Style::Question if rest.starts_with('?') && !is_json_operator(rest) => Some((1, self.next_place())),
            Style::Percent if rest.starts_with("%s") => Some((2, self.next_place())),
            Style::Dollar => numbered_place(rest, "$", 1),
            // `a[1:2]` is a part of an array.
            Style::Colon if before.ends_with(|letter: char| letter.is_alphanumeric()) => None,
            Style::Colon => numbered_place(rest, ":", 1),
            Style::ColonLetter => numbered_place(rest, ":a", 1),
            Style::At => numbered_place(rest, "@", 0),
            Style::Named => named_place(rest, is_known),
            Style::PercentNamed => percent_place(rest, is_known),
            _ => None,
        }
    }

    fn next_place(&mut self) -> Piece<'a> {
        self.next_position += 1;
        Piece::Position(self.next_position - 1)
    }
}

/// `$1`, `?1`, `:1`, `:a1` or `@0`.
fn numbered_place<'a>(rest: &str, mark: &str, first: usize) -> Option<(usize, Piece<'a>)> {
    let digits = rest.strip_prefix(mark)?;
    let length = digits.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(digits.len());
    let number: usize = digits[..length].parse().ok()?;
    Some((mark.len() + length, Piece::Number(number.checked_sub(first)?)))
}

/// `:name`, `@name` or, with the driver of MySQL for .NET, `?name`, if the log has a value with that name.
fn named_place<'a>(rest: &'a str, is_known: &dyn Fn(&str) -> bool) -> Option<(usize, Piece<'a>)> {
    let name = rest.strip_prefix([':', '@', '?'])?;
    let name = &name[..word_length(name)];
    is_known(name).then_some((name.len() + 1, Piece::Name(name)))
}

fn percent_place<'a>(rest: &'a str, is_known: &dyn Fn(&str) -> bool) -> Option<(usize, Piece<'a>)> {
    let (name, _) = rest.strip_prefix("%(")?.split_once(")s")?;
    is_known(name).then_some((name.len() + 4, Piece::Name(name)))
}

fn escaped_mark_length(rest: &str, style: Style) -> Option<usize> {
    let mark = match style {
        Style::Question => "??",
        Style::Percent | Style::PercentNamed => "%%",
        _ => return None,
    };
    rest.starts_with(mark).then_some(mark.len())
}

/// `data ?| array[...]` and `data ?& array[...]` in PostgreSQL. `? || '%'` joins texts. In Python, the values go in
/// `%s`, and `data ? %s` has an operator.
fn is_json_operator(rest: &str) -> bool {
    let is_before_place = rest[1..].trim_start().starts_with("%s");
    is_before_place || rest.starts_with("?&") || (rest.starts_with("?|") && !rest.starts_with("?||"))
}

/// The length of a text, a quoted name or a comment, if one starts here.
pub fn quoted_length(rest: &str) -> Option<usize> {
    let until = |start: usize, end: &str| rest[start..].find(end).map_or(rest.len(), |at| start + at + end.len());
    match rest.as_bytes()[0] {
        // A doubled quote inside looks like the end of one text and the start of another, which is the same here.
        b'\'' => Some(text_length(rest)),
        b'"' => Some(until(1, "\"")),
        b'`' => Some(until(1, "`")),
        b'-' if rest.starts_with("--") => Some(until(2, "\n")),
        b'/' if rest.starts_with("/*") => Some(until(2, "*/")),
        b'$' => {
            let tag_length = 2 + word_length(&rest[1..]);
            let tag = rest.get(..tag_length)?;
            let is_tag = tag.ends_with('$') && !tag[1..].starts_with(|letter: char| letter.is_ascii_digit());
            is_tag.then(|| until(tag_length, tag))
        }
        _ => None,
    }
}

/// `'C:\'` is a whole text, except in MySQL, which goes on after `\'`. A letter there says that it is one of MySQL:
/// `'it\'s'`.
fn text_length(rest: &str) -> usize {
    let mut has_escapes = false;
    for (at, _) in rest.match_indices('\'').skip(1) {
        let before = &rest[..at];
        let backslashes = before.len() - before.trim_end_matches('\\').len();
        let is_escaped = backslashes % 2 == 1;
        has_escapes |= is_escaped && rest[at + 1..].starts_with(char::is_alphanumeric);
        if !(is_escaped && has_escapes) {
            return at + 1;
        }
    }
    rest.len()
}

/// A word is taken whole, so that the `$1` of `price$1` is not a place. So is `::`, which is a cast.
fn plain_length(rest: &str) -> usize {
    if rest.starts_with("::") || rest.starts_with("@@") {
        return 2;
    }
    let first_length = rest.chars().next().map_or(1, char::len_utf8);
    word_length(rest).max(first_length)
}

pub fn word_length(text: &str) -> usize {
    text.find(|letter: char| !letter.is_alphanumeric() && letter != '_').unwrap_or(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    use super::places_of as places;

    #[test]
    fn a_question_mark_in_a_text_a_name_or_a_comment_is_not_a_place() {
        assert_eq!(places("select '?', \"a?\", `b?` /* ? */ from t where a = ? -- ?"), 1);
        assert_eq!(places("select 'it''s ?' where a = ?"), 1);
    }

    #[test]
    fn a_text_of_mysql_can_have_a_quote_after_a_backslash() {
        assert_eq!(places(r"select 'it\'s ? \'here\'' where a = ? and b = 'c' and d = ?"), 2);
        assert_eq!(places(r"select 'C:\' where a = ? and b = 'c' and d = ?"), 2);
        assert_eq!(places(r"select 'C:\\' where a = ? and b = 'c' and d = ?"), 2);
    }

    #[test]
    fn finds_a_backslash_outside_the_texts() {
        for sql in [r#"select \"id\" from t"#, r"select \* from t"] {
            assert!(has_loose_backslash(sql), "{sql}");
        }
        for sql in [r"select 'C:\x', 'it\'s' from t", r#"select "a\b", `c\d` /* \ */ from t"#] {
            assert!(!has_loose_backslash(sql), "{sql}");
        }
    }

    #[test]
    fn json_operators_of_postgresql_are_not_places() {
        assert_eq!(places("select data ?| array['a'] where b ?? 'c' and d = ?"), 1);
        assert_eq!(places("select a like ?||'%'"), 1);
        assert_eq!(places("select data ? %s and data ?| %s and b = %s"), 3);
    }

    #[test]
    fn tells_a_message_from_a_statement() {
        for text in ["Update finished", "Create user", "Delete the files from disk", "Call to undefined function f()"] {
            assert!(is_message(text), "{text}");
        }
        for text in [
            "Update t set a = 1",
            "Create table t (a int)",
            "Delete from t",
            "Call f(1)",
            "Select a",
            "UPDATE t",
            "delete t",
        ] {
            assert!(!is_message(text), "{text}");
        }
    }

    #[test]
    fn a_place_can_have_its_number_after_a_question_mark() {
        assert_eq!(places("select ?1, ?2, ?1"), 2);
        assert_eq!(places("select a ?|b, ?"), 1);
    }

    #[test]
    fn a_part_of_an_array_is_not_a_place() {
        assert_eq!(places("select a[1:2]"), 0);
        assert_eq!(places("select a[1:2] where b=:1"), 1);
    }

    #[test]
    fn with_dollar_places_a_question_mark_is_an_operator() {
        assert_eq!(places("select data ? 'a' where b = $1 or b = $2 or c = $1"), 2);
        assert_eq!(places("select $$ $1 $$, $2"), 2);
    }
}
