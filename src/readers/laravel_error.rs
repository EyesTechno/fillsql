use super::marked::Format;
use crate::literal::{self, Node};
use crate::unquoted;
use crate::value::{Doubt, Statement, Value, Values};

/// The errors of Laravel, which have the values in the statement, but without quotes:
/// ```text
/// SQLSTATE[42S02]: ... (SQL: select * from `users` where `name` = O'Brien and `id` = 7)
/// SQLSTATE[42S02]: ... (Connection: mysql, Host: 127.0.0.1, Port: 3306, Database: shop, SQL: select ...)
/// ```
/// Laravel 13 can leave a `?` in the place of each value.
pub const LARAVEL_ERROR: Format =
    Format { after_mark, whole: |text| whole(text).into_iter().collect(), without_end, has_end_mark: true };

const OLD_MARK: &str = "(SQL: ";
const CONNECTION: &str = "(Connection: ";
const MARK: &str = ", SQL: ";

/// What can follow the last parenthesis: the end of the line, the context of a log, the file with the error, or a quote.
const AFTER_END: &[&str] = &["\n", " {", " at ", " in ", " @ ", " (View: ", "\"", "`", "'"];

fn after_mark(text: &str) -> Option<&str> {
    let after_connection = || text.split_once(CONNECTION).and_then(|(_, rest)| rest.split_once(MARK));
    text.split_once(OLD_MARK).or_else(after_connection).map(|(_, sql)| sql)
}

/// A text can have a parenthesis too, so the last one needs something after it that is not part of a statement.
fn whole(text: &str) -> Option<Statement> {
    let mut open = 0;
    let end = text.char_indices().find(|(at, letter)| {
        open += i32::from(*letter == '(') - i32::from(*letter == ')');
        let after = &text[at + letter.len_utf8()..];
        let is_end = after.trim().is_empty() || AFTER_END.iter().any(|start| after.starts_with(start));
        *letter == ')' && open < 0 && is_end
    });
    end.map(|(at, _)| statement(&without_escapes(&text[..at])))
}

/// The log of Laravel has the error again in JSON, with `\"` in place of each quote.
fn without_escapes(sql: &str) -> String {
    let json = sql.contains("\\\"").then(|| literal::read_all(&format!("\"{sql}\"")));
    match json.flatten() {
        Some(Node::Text(text)) => text,
        _ => sql.to_string(),
    }
}

fn statement(sql: &str) -> Statement {
    let Some(read) = unquoted::read(sql) else {
        return Statement::new(sql, Values::InPlace).with_doubt(Some(Doubt::Unquoted));
    };
    // With numbers only, there is nothing to put between quotes.
    if read.sql == sql {
        return Statement::new(sql, Values::Ordered(Vec::new()));
    }
    let has_texts = read.values.iter().any(|value| *value != Value::Missing);
    Statement::new(&read.sql, Values::Ordered(read.values)).with_doubt(has_texts.then_some(Doubt::Unquoted))
}

fn without_end(sql: &str) -> Statement {
    Statement::new(sql, Values::InPlace).with_doubt(Some(Doubt::Interrupted))
}
