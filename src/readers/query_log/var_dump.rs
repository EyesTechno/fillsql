//! `var_dump`, which writes the length of each text in bytes:
//! ```text
//! ["query"]=>
//! string(37) "select * from "users" where "id" = ?"
//! ["bindings"]=>
//! array(1) {
//!   [0]=>
//!   int(7)
//! }
//! ```

use super::{has_lost_bytes, Form, Token};
use crate::literal::{self, Node};
use crate::value::Value;

pub const VAR_DUMP: Form = Form {
    is_start: |line| [r#"["query"]=>"#, r#"["raw_query"]=>"#].contains(&line.trim()),
    goes_on: |item, next| text_of(item).is_some_and(|(length, text)| text.len() <= length && !ends_before(text, next)),
    tokens,
};

/// A text whose lines ended in `\r\n` is shorter in the log.
fn ends_before(text: &str, next: &str) -> bool {
    let next = next.trim();
    text.len() > 1 && text.ends_with('"') && (next == "}" || next.ends_with("]=>"))
}

fn tokens(item: &str) -> Vec<Token> {
    let text = item.trim_start();
    if text == "}" {
        return vec![Token::End];
    }
    if let Some(key) = text.strip_prefix('[').and_then(|text| text.strip_suffix("]=>")) {
        return vec![Token::Key(key.trim_matches('"').to_string())];
    }
    if text.ends_with('{') {
        return vec![Token::Start];
    }
    vec![Token::Value(read_value(text))]
}

/// `int(7)`, `float(1.5)`, `bool(true)`, `NULL` or `string(3) "abc"`
fn read_value(item: &str) -> Value {
    if let Some((_, text)) = text_of(item) {
        let text = text.strip_suffix('"').unwrap_or(text);
        return if has_lost_bytes(text) { Value::Missing } else { Value::Text(text.to_string()) };
    }
    let inside = item.split_once('(').and_then(|(_, inside)| inside.strip_suffix(')')).unwrap_or(item);
    literal::read_all(inside).map_or(Value::Missing, Node::into_value)
}

/// The length that the text has to have, and what has come of it, with its last quote.
fn text_of(item: &str) -> Option<(usize, &str)> {
    let (length, text) = item.trim_start().strip_prefix("string(")?.split_once(") \"")?;
    Some((length.parse().ok()?, text))
}
