use super::datasource_proxy::value_of;
use super::{Reader, LONGEST_TEXT};
use crate::line::Line;
use crate::sql::{continues_sql, count_places, looks_like_sql, split};
use crate::value::{Doubt, Statement, Value, Values};

/// The values are below the statement, without quotes. A batch has a line for each row:
/// ```text
/// [EL Fine]: sql: 2025.09.10 15:50:20.630--ClientSession(-62455)--Connection(8397)--SELECT * FROM t WHERE a = ?
///         bind => [Ann]
/// ```
#[derive(Default)]
pub struct EclipseLink {
    sql: Option<String>,
    has_values: bool,
    doubt: Option<Doubt>,
}

/// What can come before the statement.
const PARTS: &[&str] = &["ServerSession(", "ClientSession(", "Connection(", "Thread("];
const PART_END: &str = ")--";
/// `Execute query ReadObjectQuery(... sql="SELECT ...")` comes before the statement itself, with the level FINEST.
const QUERY_NOTE: &str = "Execute query ";
const ENTRY_START: &str = "[EL ";
const VALUES_START: &str = "bind => [";
/// `bind => [2 parameters bound]`, unless `eclipselink.logging.parameters` is on.
const HIDDEN_ENDS: &[&str] = &[" parameter bound", " parameters bound"];

impl Reader for EclipseLink {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        if let Some(message) = message_of(&line.text) {
            let mut statements = self.finish();
            let (sql, values) = message.split_once(VALUES_START).map_or((message, None), |(a, b)| (a, Some(b)));
            self.sql = Some(sql.to_string()).filter(|sql| looks_like_sql(sql));
            statements.extend(values.and_then(|values| self.with_values(values)));
            return statements;
        }
        if let Some(values) = line.text.trim_start().strip_prefix(VALUES_START) {
            return self.with_values(values).into_iter().collect();
        }
        let has_values = self.has_values;
        let Some(sql) = self.sql.as_mut().filter(|sql| !has_values && sql.len() < LONGEST_TEXT) else {
            return self.finish();
        };
        let is_end = line.starts_entry() || line.text.starts_with(ENTRY_START) || line.text.trim().is_empty();
        if is_end {
            return self.finish();
        }
        if continues_sql(&line.text) {
            sql.push('\n');
            sql.push_str(&line.text);
        } else {
            // If the values come after this, it was a part of the statement that does not look like one.
            self.doubt.get_or_insert(Doubt::Interrupted);
        }
        Vec::new()
    }

    fn finish(&mut self) -> Vec<Statement> {
        let has_values = std::mem::take(&mut self.has_values);
        let doubt = self.doubt.take();
        let sql = self.sql.take().filter(|_| !has_values);
        sql.map(|sql| Statement::without_values(&sql).with_doubt(doubt)).into_iter().collect()
    }

    fn is_in_statement(&self) -> bool {
        self.sql.is_some() && !self.has_values
    }

    fn doubt(&mut self, doubt: Doubt) {
        if self.is_in_statement() {
            self.doubt.get_or_insert(doubt);
        }
    }
}

impl EclipseLink {
    fn with_values(&mut self, text: &str) -> Option<Statement> {
        let sql = self.sql.as_ref()?;
        self.has_values = true;
        let places = count_places(&split(sql, &Values::Ordered(Vec::new())));
        let values = match text.trim_end().strip_suffix(']') {
            Some(list) if !HIDDEN_ENDS.iter().any(|end| list.ends_with(end)) => values_of(list, places),
            _ => vec![Value::Missing; places],
        };
        Some(Statement::new(sql, Values::Ordered(values)).with_doubt(self.doubt))
    }
}

/// If a text has a comma, there are more values than places, and nothing is filled.
fn values_of(list: &str, places: usize) -> Vec<Value> {
    match places {
        1 => vec![value_of(list)],
        _ => list.split(", ").map(value_of).collect(),
    }
}

/// What follows `ServerSession(1)--Connection(2)--Thread(Thread[main,5,main])--`.
fn message_of(text: &str) -> Option<&str> {
    let start = PARTS.iter().filter_map(|part| text.find(part)).min()?;
    let mut message = &text[start..];
    while PARTS.iter().any(|part| message.starts_with(part)) {
        message = message.split_once(PART_END)?.1;
    }
    (!message.starts_with(QUERY_NOTE)).then_some(message)
}
