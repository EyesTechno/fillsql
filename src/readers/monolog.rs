use super::marked::Format;
use super::Reader;
use crate::line::Line;
use crate::literal::{self, Node};
use crate::object::{statement_of, values_of};
use crate::sql::{self, count_places, looks_like_sql};
use crate::value::{Doubt, Statement, Value, Values};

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

/// The messages that are not a statement and have it only in their context: `local.DEBUG: Query {"sql":"...","bindings":[42]}`
#[derive(Default)]
pub struct MonologContext;

impl Reader for MonologContext {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        let message = after_mark(&line.text).filter(|message| !looks_like_sql(message));
        message.and_then(statement_in_context).into_iter().collect()
    }

    fn finish(&mut self) -> Vec<Statement> {
        Vec::new()
    }

    fn is_in_statement(&self) -> bool {
        false
    }

    fn doubt(&mut self, _: Doubt) {}
}

fn after_mark(text: &str) -> Option<&str> {
    let (_, message) = LEVELS.iter().find_map(|level| text.split_once(level))?;
    Some(DOCTRINE_ACTIONS.iter().find_map(|action| message.strip_prefix(action)).unwrap_or(message))
}

fn whole(text: &str) -> Option<Statement> {
    statement_in_context(text).map(with_marks_in_place).or_else(|| statement_before_context(text))
}

/// Doctrine writes the values if there are any. Without them, a `?` is an operator.
fn with_marks_in_place(statement: Statement) -> Statement {
    let has_no_values = statement.values == Values::Ordered(Vec::new());
    let values = if has_no_values { Values::InPlace } else { statement.values };
    Statement { values, ..statement }
}

fn statement_in_context(text: &str) -> Option<Statement> {
    let mut objects = text.match_indices(" {").filter_map(|(at, _)| literal::read(&text[at + 1..]));
    objects.find_map(|(object, _)| match object {
        Node::Map(pairs, _) => statement_of(&pairs, &["sql"])
            .map(|statement| Statement { values: without_cut_values(statement.values), ..statement }),
        _ => None,
    })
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
        let sql = &text[..at];
        values_of(without_time(values, sql)).map(|values| Statement::new(sql, without_cut_values(values)))
    })
}

/// A listener of Laravel often writes the time too: `{"bindings":[42],"time":2.84}` or `[[42],2.84]`.
fn without_time(context: Node, sql: &str) -> Node {
    match context {
        Node::Map(pairs, text) => match pairs.iter().find(|(name, _)| name.name() == Some("bindings")) {
            Some((_, values)) => values.clone(),
            None => Node::Map(pairs, text),
        },
        Node::List(nodes) => match &nodes[..] {
            [Node::List(values), Node::Bare(time)] if is_time(time, values.len(), sql) => Node::List(values.clone()),
            _ => Node::List(nodes),
        },
        context => context,
    }
}

/// With two places, `[[1,2],3]` can also be a list and a number.
fn is_time(text: &str, values: usize, sql: &str) -> bool {
    let places = count_places(&sql::split(sql, &Values::Ordered(Vec::new())));
    places == values && (places != 2 || text.contains('.'))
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
