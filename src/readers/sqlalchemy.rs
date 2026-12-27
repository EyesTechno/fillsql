use super::Reader;
use crate::line::Line;
use crate::literal::{self, Node};
use crate::sql::looks_like_sql;
use crate::value::{Statement, Value, Values};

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
    /// A line of something else came before the values, so the statement can have more lines after it.
    is_interrupted: bool,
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
        } else if let Some((_, values)) = line.text.split_once(ERROR_VALUES) {
            return self.end_with(values.trim_end().trim_end_matches(']'), true);
        } else if let Some(message) = engine_message(line) {
            return self.read_message(message);
        } else if self.is_in_statement && !line.starts_entry() {
            self.go_on(&line.text);
        } else {
            self.is_interrupted |= self.is_in_statement;
            self.is_in_statement = false;
        }
        Vec::new()
    }

    fn finish(&mut self) -> Vec<Statement> {
        Vec::new()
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
        self.sql = Some(sql.to_string());
        self.is_in_statement = true;
        self.is_interrupted = false;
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
        let mut statements: Vec<Statement> = match node {
            Some(node) => sets_of_values(node).into_iter().map(|values| Statement::new(sql, values)).collect(),
            None => vec![Statement::without_values(sql)],
        };
        for statement in &mut statements {
            statement.is_interrupted = self.is_interrupted;
        }
        statements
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
