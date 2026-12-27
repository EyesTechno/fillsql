use super::{Reader, LONGEST_TEXT};
use crate::change::goes_on_with;
use crate::line::Line;
use crate::literal::{self, Node};
use crate::sql::{continues_sql, looks_like_sql};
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
    is_error: bool,
    is_in_statement: bool,
    /// A statement whose values had not come when the next one started.
    without_values: Option<Statement>,
    doubt: Option<Doubt>,
    /// Where the first line that does not look like SQL starts.
    strange_from: Option<usize>,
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
            return self.start(sql, true);
        } else if let Some((_, values)) = line.text.split_once(ERROR_VALUES) {
            return self.end_with(values.trim_end().trim_end_matches(']'));
        } else if let Some(message) = engine_message(line) {
            return self.read_message(message);
        } else if self.is_in_statement && self.is_closed_error() {
            self.is_in_statement = false;
        } else if self.is_in_statement && !line.starts_entry() && !self.is_too_long() {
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
        let last = self.take_without_values();
        self.take_other_than(last.as_ref()).into_iter().chain(last).collect()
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
            Some((_, values)) => self.end_with(values),
            None if self.sql.is_some() && message.starts_with(['(', '{', '[']) && !looks_like_sql(message) => {
                self.end_with(message)
            }
            None => self.start(message, false),
        }
    }

    /// Returns the statement before the last one, if its values will not come any more.
    fn start(&mut self, sql: &str, is_error: bool) -> Vec<Statement> {
        let last = self.take_without_values();
        let finished = self.take_other_than(last.as_ref());
        self.without_values = last;
        self.sql = Some(sql.to_string());
        self.is_error = is_error;
        self.is_in_statement = true;
        self.doubt = None;
        self.strange_from = None;
        finished.into_iter().collect()
    }

    /// The statement of an error ends with the bracket that closes `[SQL: `.
    fn is_closed_error(&self) -> bool {
        let is_closed =
            |sql: &String| sql.trim_end().ends_with(']') && sql.matches(']').count() > sql.matches('[').count();
        self.is_error && self.sql.as_ref().is_some_and(is_closed)
    }

    fn is_too_long(&self) -> bool {
        self.sql.as_ref().is_some_and(|sql| sql.len() >= LONGEST_TEXT)
    }

    fn take_sql(&mut self) -> Option<String> {
        let sql = self.sql.take()?;
        let sql = if self.is_error { sql.trim_end().trim_end_matches(']') } else { sql.trim_end() };
        looks_like_sql(sql).then(|| without_copy(sql).to_string())
    }

    fn take_without_values(&mut self) -> Option<Statement> {
        // Without its bracket, the statement of an error can have a part of what the person wrote after it.
        if self.is_error && !self.is_closed_error() {
            self.sql = None;
        }
        let sql = self.take_sql()?;
        let sql = without_text_after(&sql);
        let mut statement = Statement::without_values(sql).with_doubt(self.doubt_of(sql));
        let names = names_of_places(&statement.sql);
        if !names.is_empty() {
            statement.values = Values::Named(names.into_iter().map(|name| (name, Value::Missing)).collect());
        }
        Some(statement)
    }

    /// The statement whose values did not come. Two loggers can write the same one twice, and an error has it again.
    fn take_other_than(&mut self, next: Option<&Statement>) -> Option<Statement> {
        self.without_values.take().filter(|before| next.map_or(true, |next| next.sql != before.sql))
    }

    fn go_on(&mut self, text: &str) {
        if let Some(sql) = &mut self.sql {
            if !goes_on_with(sql, text) {
                self.strange_from.get_or_insert(sql.len());
            }
            sql.push('\n');
            sql.push_str(text);
        }
    }

    fn doubt_of(&self, sql: &str) -> Option<Doubt> {
        let has_strange_lines = self.strange_from.is_some_and(|start| start < sql.len());
        self.doubt.or(has_strange_lines.then_some(Doubt::Interrupted))
    }

    fn end_with(&mut self, values: &str) -> Vec<Statement> {
        self.is_in_statement = false;
        let Some(sql) = self.take_sql() else {
            return Vec::new();
        };
        // After the values of an error there can be a link to the documentation.
        let node = literal::read(values).map(|(node, _)| node);
        let statements: Vec<Statement> = match node {
            Some(node) => sets_of_values(node).into_iter().map(|values| Statement::new(&sql, values)).collect(),
            None => vec![Statement::without_values(&sql)],
        };
        // The engine writes the values after each statement, but not the names of the threads. An error has its own.
        let before = self.take_other_than(statements.first());
        let is_mixed = before.is_some() && !self.is_error;
        let doubt = self.doubt_of(&sql).or(is_mixed.then_some(Doubt::Mixed));
        let statements = statements.into_iter().map(|statement| statement.with_doubt(doubt));
        before.into_iter().chain(statements).collect()
    }
}

/// Two loggers can write each message, and the second one without a header: its copy looks like the next lines of the
/// statement.
fn without_copy(sql: &str) -> &str {
    let halves = sql.match_indices('\n').map(|(at, _)| sql.split_at(at));
    halves.into_iter().find(|(first, second)| first.trim() == second.trim()).map_or(sql, |(first, _)| first)
}

/// If no values say where the statement ends, it ends at an empty line that has no SQL after it.
fn without_text_after(sql: &str) -> &str {
    let is_end =
        |at: &usize| sql[*at..].trim_start_matches('\n').lines().next().is_some_and(|next| !continues_sql(next));
    sql.match_indices("\n\n").map(|(at, _)| at).find(is_end).map_or(sql, |end| &sql[..end])
}

/// The `name` of each `%(name)s`.
fn names_of_places(sql: &str) -> Vec<String> {
    let after_marks = sql.split("%(").skip(1);
    after_marks.filter_map(|rest| rest.split_once(")s")).map(|(name, _)| name.to_string()).collect()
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
