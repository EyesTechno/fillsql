use super::Reader;
use crate::line::Line;
use crate::literal::{self, Node};
use crate::sql::looks_like_sql;
use crate::value::{Doubt, Statement, Value, Values};

/// The log of the engine, where a statement can take several lines:
/// ```text
/// INFO sqlalchemy.engine.Engine SELECT * FROM users
/// WHERE id = ?
/// INFO sqlalchemy.engine.Engine [generated in 0.0001s] (42,)
/// ```
/// and the end of an error: `[SQL: SELECT ...]` and `[parameters: (42,)]`.
#[derive(Default)]
pub struct SqlAlchemy {
    /// The statement that waits for its values.
    sql: Option<String>,
    is_in_statement: bool,
    /// A statement whose values had not come when the next one started.
    without_values: Option<String>,
    doubt: Option<Doubt>,
}

const LOGGER: &str = "sqlalchemy.engine";
const LOGGER_ENDS: &[&str] = &[".base.Engine", ".Engine", ".base.OptionEngine"];
const ERROR_SQL: &str = "[SQL: ";
const ERROR_VALUES: &str = "[parameters: ";

/// What the engine writes before the values since version 1.4.
const CACHE_NOTES: &[&str] =
    &["[generated in", "[cached since", "[no key", "[raw sql", "[caching disabled", "[dialect", "[insertmanyvalues"];

impl Reader for SqlAlchemy {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        if let Some((_, sql)) = line.text.split_once(ERROR_SQL) {
            self.start(sql);
            self.without_values = None;
        } else if let Some((_, values)) = line.text.split_once(ERROR_VALUES) {
            return self.end_with(values.trim_end().trim_end_matches(']'), true);
        } else if let Some(message) = engine_message(line) {
            return self.read_message(message);
        } else if self.is_in_statement && !line.starts_entry() {
            self.go_on(&line.text);
        } else {
            // The statement can have more lines after this one, which is of something else.
            if self.is_in_statement {
                self.doubt(Doubt::Interrupted);
            }
            self.is_in_statement = false;
        }
        Vec::new()
    }

    fn finish(&mut self) -> Vec<Statement> {
        Vec::new()
    }

    fn is_in_statement(&self) -> bool {
        self.is_in_statement
    }

    fn doubt(&mut self, doubt: Doubt) {
        self.doubt.get_or_insert(doubt);
    }
}

impl SqlAlchemy {
    fn read_message(&mut self, message: &str) -> Vec<Statement> {
        let after_note = CACHE_NOTES.iter().any(|note| message.starts_with(note)).then(|| message.split_once("] "));
        match after_note.flatten() {
            Some((_, values)) => self.end_with(values, false),
            None if self.sql.is_some() && message.starts_with(['(', '{', '[']) && !looks_like_sql(message) => {
                self.end_with(message, false)
            }
            None => {
                self.start(message);
                Vec::new()
            }
        }
    }

    fn start(&mut self, sql: &str) {
        self.without_values = self.sql.replace(sql.to_string()).filter(|sql| looks_like_sql(sql));
        self.is_in_statement = true;
        self.doubt = None;
    }

    fn go_on(&mut self, text: &str) {
        if let Some(sql) = &mut self.sql {
            sql.push('\n');
            sql.push_str(text);
        }
    }

    fn end_with(&mut self, values: &str, is_error: bool) -> Vec<Statement> {
        self.is_in_statement = false;
        let Some(sql) = self.sql.take() else {
            return Vec::new();
        };
        let sql = if is_error { sql.trim_end().trim_end_matches(']') } else { &sql };
        if !looks_like_sql(sql) {
            return Vec::new();
        }
        // After the values of an error there can be a link to the documentation.
        let node = literal::read(values).map(|(node, _)| node);
        let statements: Vec<Statement> = match node {
            Some(node) => sets_of_values(node).into_iter().map(|values| Statement::new(sql, values)).collect(),
            None => vec![Statement::without_values(sql)],
        };
        // The engine writes the values after each statement, but not the names of the threads. Two loggers can write
        // the same statement twice.
        let is_mixed = self.without_values.take().is_some_and(|before| before.trim_end() != sql.trim_end());
        let doubt = self.doubt.or(is_mixed.then_some(Doubt::Mixed));
        statements.into_iter().map(|statement| statement.with_doubt(doubt)).collect()
    }
}

/// `INFO sqlalchemy.engine.Engine SELECT`, `INFO:sqlalchemy.engine.Engine:SELECT` or
/// `INFO [sqlalchemy.engine.Engine] SELECT`.
fn engine_message(line: &Line) -> Option<&str> {
    let (_, after) = line.text.split_once(LOGGER)?;
    let after = LOGGER_ENDS.iter().find_map(|end| after.strip_prefix(end))?;
    let after = after.strip_prefix(']').unwrap_or(after);
    Some(after.trim_start_matches([' ', ':', '-', '|']))
}

/// With several sets of values, the statement runs once for each: `[(1, 'a'), (2, 'b')]`.
fn sets_of_values(node: Node) -> Vec<Values> {
    match node {
        Node::Map(pairs, _) => vec![Values::Named(named(pairs))],
        Node::List(nodes) | Node::Tuple(nodes) if is_several_sets(&nodes) => {
            nodes.into_iter().filter(is_set).flat_map(sets_of_values).collect()
        }
        Node::List(nodes) | Node::Tuple(nodes) => {
            vec![Values::Ordered(nodes.into_iter().map(Node::into_value).collect())]
        }
        _ => Vec::new(),
    }
}

fn is_several_sets(nodes: &[Node]) -> bool {
    nodes.len() > 1 && nodes.first().is_some_and(is_set)
}

fn is_set(node: &Node) -> bool {
    matches!(node, Node::Tuple(_) | Node::List(_) | Node::Map(..))
}

fn named(pairs: Vec<(Node, Node)>) -> Vec<(String, Value)> {
    pairs.into_iter().filter_map(|(name, value)| Some((name.into_name()?, value.into_value()))).collect()
}
