//! `var_export`, which is also what `Log::info(DB::getQueryLog())` writes:
//! ```text
//! 'query' => 'select * from "users" where "name" = ?',
//! 'bindings' =>
//! array (
//!   0 => 'O\'Brien',
//! ),
//! ```

use super::{Form, Token};
use crate::literal::{self, Node};
use crate::value::Value;

pub const VAR_EXPORT: Form = Form {
    is_start: |line| ["'query' => '", "'raw_query' => '"].iter().any(|start| line.trim_start().starts_with(start)),
    goes_on: |item, _next| {
        split_key(item).is_some_and(|(_, value)| value.starts_with('\'') && split_text(value).is_none())
    },
    tokens,
};

fn tokens(item: &str) -> Vec<Token> {
    let text = item.trim();
    if text.starts_with(')') {
        return vec![Token::End];
    }
    let (key, value) = match split_key(text) {
        Some((key, value)) => (Some(Token::Key(key.trim_matches('\'').to_string())), value),
        None => (None, text),
    };
    // `array (`, or `\Illuminate\Support\Carbon::__set_state(array(`
    let value = if value.ends_with('(') { Some(Token::Start) } else { read_value(value).map(Token::Value) };
    key.into_iter().chain(value).collect()
}

/// `'query' => ...`, which can have its value in the next line.
fn split_key(item: &str) -> Option<(&str, &str)> {
    let (key, value) = item.trim_start().split_once(" =>")?;
    let is_key = !key.contains(' ');
    is_key.then_some((key, value.trim_start()))
}

fn read_value(value: &str) -> Option<Value> {
    if value.starts_with('\'') {
        return Some(match split_text(value) {
            Some((text, "" | ",")) => Value::Text(text),
            // With a zero inside, it is several texts: `'a' . "\0" . 'b'`.
            _ => Value::Missing,
        });
    }
    let value = value.trim_end_matches(',');
    (!value.is_empty()).then(|| literal::read_all(value).map_or(Value::Missing, Node::into_value))
}

/// The text at the start of `value`, if its last quote has come, and what follows it. Only `\'` and `\\` are escapes.
fn split_text(value: &str) -> Option<(String, &str)> {
    let mut text = String::new();
    let mut letters = value.strip_prefix('\'')?.chars();
    loop {
        match letters.next()? {
            '\'' => return Some((text, letters.as_str())),
            '\\' => text.push(letters.next()?),
            letter => text.push(letter),
        }
    }
}
