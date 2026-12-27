//! `dump` and `dd`, in a terminal or copied from the page. The quotes inside a text have no mark:
//! ```text
//! "query" => "select * from "users" where "id" = ? and "note" = ? and "born" < ?"
//! "bindings" => array:3 [▼
//!   0 => 7
//!   1 => """
//!     one\n
//!     two
//!     """
//!   2 => Illuminate\Support\Carbon @1704164645 {#14
//!     date: 2024-01-02 03:04:05.0 UTC (+00:00)
//!   }
//! ]
//! ```

use super::{Form, Token, BINDINGS, DATE, QUERY};
use crate::literal::{self, Node};
use crate::sql::looks_like_sql;
use crate::value::Value;

pub const DUMP: Form = Form {
    is_start: |line| {
        [r#""query" => ""#, r#""raw_query" => ""#].iter().any(|start| line.trim_start().starts_with(start))
    },
    goes_on: |item, _next| has_open_text(item),
    tokens,
};

/// `->dump()` and `->dd()` of a query write the statement and then its values:
/// ```text
/// 1 "select * from "users" where "id" = ?"
/// 2 array:1 [
///   0 => 7
/// ]
/// ```
pub const BUILDER: Form = Form {
    is_start: |line| builder_sql(line).is_some(),
    goes_on: |item, next| (builder_sql(item).is_some() && starts_array(without_label(next))) || has_open_text(item),
    tokens: builder_tokens,
};

const BLOCK_MARK: &str = "\"\"\"";
/// The page writes an arrow where a person can close a long text, and another one where they can open it.
const CLOSED_ARROW: &str = " ▶";
const OPEN_ARROW: &str = " ◀";

fn tokens(item: &str) -> Vec<Token> {
    let text = item.trim_start();
    if text.starts_with([']', '}']) {
        return vec![Token::End];
    }
    let Some((key, value)) = split_key(text) else {
        return Vec::new();
    };
    let value = if key == QUERY { readable_sql(value) } else { value.to_string() };
    let mut tokens = vec![Token::Key(key.to_string())];
    if key == DATE {
        tokens.push(Token::Value(Value::Text(value)));
    } else {
        tokens.extend(value_tokens(without_source(&value)));
    }
    tokens
}

/// A tab looks like `\t`, which in a value could also be a part of `App\tag`. And the page can show only the start of a
/// long statement.
fn readable_sql(value: &str) -> String {
    value.replace("\\t", "\t").replace(CLOSED_ARROW, " ...")
}

fn builder_tokens(item: &str) -> Vec<Token> {
    let (first_line, array) = item.split_once('\n').unwrap_or((item, ""));
    match builder_sql(first_line) {
        // Without an array after it, it can be any line of a program.
        Some(_) if array.is_empty() => Vec::new(),
        Some(sql) => {
            let array = value_tokens(without_source(without_label(array)));
            let mut tokens = vec![Token::Key(QUERY.to_string()), Token::Value(Value::Text(sql.to_string()))];
            tokens.push(Token::Key(BINDINGS.to_string()));
            tokens.extend(array);
            tokens
        }
        None => tokens(item),
    }
}

fn builder_sql(line: &str) -> Option<&str> {
    let sql = without_label(without_source(line)).strip_prefix('"')?.strip_suffix('"')?;
    looks_like_sql(sql).then_some(sql)
}

/// `1 ` or `2 `, which newer versions write before each thing if there are several.
fn without_label(line: &str) -> &str {
    line.strip_prefix(['1', '2']).and_then(|line| line.strip_prefix(' ')).unwrap_or(line)
}

fn starts_array(text: &str) -> bool {
    text.starts_with("array:") || text.starts_with("[]")
}

/// Laravel writes `// routes/web.php:12` at the end of the first line.
fn without_source(text: &str) -> &str {
    let text = text.trim_end();
    match text.rsplit_once(" // ") {
        Some((before, source)) if before.ends_with(['"', '[', ']', '▼', '▶']) && !source.contains(['"', ' ']) => {
            before
        }
        _ => text,
    }
}

/// `"query" => ...`, `0 => ...` or, in an object, `date: ...`
fn split_key(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_start();
    let (key, value) = text.split_once(" => ").or_else(|| text.split_once(": "))?;
    Some((key.trim_matches('"'), value))
}

fn has_open_text(item: &str) -> bool {
    let Some((_, value)) = split_key(item) else {
        return false;
    };
    let value = without_source(value);
    match value.strip_prefix(BLOCK_MARK) {
        Some(block) => !block.ends_with(BLOCK_MARK),
        // A terminal can cut a long line in two.
        None => value.starts_with('"') && (value.len() == 1 || !value.ends_with('"')),
    }
}

fn value_tokens(value: &str) -> Vec<Token> {
    if value == "[]" {
        return vec![Token::Start, Token::End];
    }
    // `array:2 [▶]`, `array:2 [ …2]` or `App\\Models\\User {#12}`, whose inside is not there.
    let is_closed = value.ends_with([']', '}']);
    let is_open = starts_array(value) || value.contains(" {");
    if !value.contains('"') && (is_closed || is_open) {
        return vec![if is_closed { Token::Value(Value::Missing) } else { Token::Start }];
    }
    vec![Token::Value(read_value(value))]
}

fn read_value(value: &str) -> Value {
    if value.starts_with('"') && value.contains(CLOSED_ARROW) {
        return Value::Missing;
    }
    if let Some(block) = value.strip_prefix(BLOCK_MARK) {
        return Value::Text(read_block(block));
    }
    match value.strip_prefix('"').and_then(|text| text.strip_suffix('"')) {
        Some(text) => Value::Text(text.strip_suffix(OPEN_ARROW).unwrap_or(text).to_string()),
        // `b"..."` has bytes that are not UTF-8, and its letters are other ones.
        None if value.starts_with('b') => Value::Missing,
        None => literal::read_all(value).map_or(Value::Missing, Node::into_value),
    }
}

/// Each line but the last one ends with `\n`, and all of them have the same spaces before them as the `"""` at the end.
fn read_block(block: &str) -> String {
    let lines: Vec<&str> = block.lines().skip(1).collect();
    let Some((end, lines)) = lines.split_last() else {
        return String::new();
    };
    let margin = end.len() - end.trim_start().len();
    lines.iter().map(|line| with_line_break(line.get(margin..).unwrap_or_default())).collect()
}

fn with_line_break(line: &str) -> String {
    let Some(line) = line.strip_suffix("\\n") else {
        return line.to_string();
    };
    match line.strip_suffix("\\r") {
        Some(line) => format!("{line}\r\n"),
        None => format!("{line}\n"),
    }
}
