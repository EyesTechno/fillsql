use super::marked::Format;
use crate::literal::{self, Node};
use crate::object::values_of;
use crate::value::{Statement, Value, Values};

/// The logger of Symfony and Laravel, which writes a message, its context and what is common to all of them:
/// ```text
/// [2024-01-27 09:12:50] doctrine.DEBUG: SELECT * FROM users WHERE id = ? [42] []
/// [2024-01-27 09:12:50] doctrine.DEBUG: Executing statement: SELECT ... (parameters: ...) {"sql":"...","params":{"1":42}} []
/// [2024-01-27 09:12:50] local.INFO: select * from `users` where `id` = ? [42]
/// ```
pub const MONOLOG: Format = Format {
    after_mark,
    whole: |text| whole(text).into_iter().collect(),
    without_end: Statement::without_values,
    has_end_mark: false,
};

const LEVELS: &[&str] = &[".DEBUG: ", ".INFO: ", ".NOTICE: ", ".WARNING: ", ".ERROR: ", ".CRITICAL: "];
const DOCTRINE_ACTIONS: &[&str] = &["Executing statement: ", "Executing query: "];

/// Symfony cuts the long texts of the statements of Doctrine, and it does not write the ones that are not UTF-8.
const CUT_END: &str = " [...]";
const BINARY: &str = "(binary value)";
/// Monolog writes `[object] (Ramsey\\Uuid\\Uuid: \"...\")` for what is not a text or a number.
const OBJECT: &str = "[object] (";

fn after_mark(text: &str) -> Option<&str> {
    let (_, message) = LEVELS.iter().find_map(|level| text.split_once(level))?;
    Some(DOCTRINE_ACTIONS.iter().find_map(|action| message.strip_prefix(action)).unwrap_or(message))
}

fn whole(text: &str) -> Option<Statement> {
    statement_in_context(text).or_else(|| statement_before_context(text))
}

fn statement_in_context(text: &str) -> Option<Statement> {
    let (Node::Map(pairs, _), _) = literal::read(&text[text.find("{\"sql\":")?..])? else {
        return None;
    };
    let mut sql = None;
    let mut values = Values::InPlace;
    for (key, value) in pairs {
        match (key.into_name()?.as_str(), value) {
            ("sql", Node::Text(text)) => sql = Some(text),
            ("params", value) => values = without_cut_values(values_of(value)?),
            _ => {}
        }
    }
    Some(Statement::new(&sql?, values))
}

/// A `[` can be part of the statement: the values are what has only the common part after it, if it has something.
fn statement_before_context(text: &str) -> Option<Statement> {
    text.match_indices([' ', '\n']).find_map(|(at, _)| {
        let context = &text[at + 1..];
        if !context.starts_with(['[', '{']) {
            return None;
        }
        let (values, common) = literal::read(context)?;
        let has_common = common.starts_with(['[', '{']) && literal::read_all(common).is_some();
        if !common.trim().is_empty() && !has_common {
            return None;
        }
        values_of(values).map(|values| Statement::new(&text[..at], without_cut_values(values)))
    })
}

fn without_cut_values(values: Values) -> Values {
    let known = |value| match value {
        Value::Text(text) if text.ends_with(CUT_END) || text.starts_with(OBJECT) || text == BINARY => Value::Missing,
        value => value,
    };
    match values {
        Values::Ordered(values) => Values::Ordered(values.into_iter().map(known).collect()),
        Values::Named(values) => Values::Named(values.into_iter().map(|(name, value)| (name, known(value))).collect()),
        Values::InPlace => Values::InPlace,
    }
}
