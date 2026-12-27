//! `print_r`, which writes no quotes and no types:
//! ```text
//! [query] => select * from "users" where "id" = ?
//! [bindings] => Array
//!     (
//!         [0] => 7
//!     )
//! ```

use super::{has_lost_bytes, Form, Token};
use crate::value::Value;

pub const PRINT_R: Form = Form {
    is_start: |line| ["[query] => ", "[raw_query] => "].iter().any(|start| line.trim_start().starts_with(start)),
    goes_on,
    tokens,
};

/// Nothing says where a text ends, so it ends where another item starts.
fn goes_on(item: &str, next: &str) -> bool {
    let next_mark = next.trim();
    split_key(item).is_some() && split_key(next).is_none() && !["(", ")"].contains(&next_mark)
}

fn tokens(item: &str) -> Vec<Token> {
    let Some((key, value)) = split_key(item) else {
        return if item.trim() == ")" { vec![Token::End] } else { Vec::new() };
    };
    let is_start = value == "Array" || value.ends_with(" Object");
    let value = match value {
        _ if is_start => Token::Start,
        // A null, a false and an empty text look the same.
        "" => Token::Value(Value::Missing),
        value if has_lost_bytes(value) => Token::Value(Value::Missing),
        value => Token::Value(Value::guess(value)),
    };
    vec![Token::Key(key.to_string()), value]
}

/// `[query] => ...`
fn split_key(item: &str) -> Option<(&str, &str)> {
    let (key, value) = item.trim_start().strip_prefix('[')?.split_once("] =>")?;
    let is_name = !key.contains(['[', ' ', '\n']);
    is_name.then(|| (key, value.strip_prefix(' ').unwrap_or(value).trim_end_matches('\n')))
}
