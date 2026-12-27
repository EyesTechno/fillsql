use super::Reader;
use crate::change::needs_more;
use crate::line::Line;
use crate::literal::{self, Node};
use crate::sql::{is_piece_of_sql, looks_like_sql};
use crate::value::{Doubt, Statement, Value, Values};

/// `User Load (0.3ms)  SELECT ... WHERE "id" = $1 LIMIT $2  [["id", 1], ["LIMIT", 1]]`
///
/// A statement that the program wrote in several lines is in several lines here too.
#[derive(Default)]
pub struct Rails {
    sql: Option<String>,
    doubt: Option<Doubt>,
}

const AFTER_TIME: &str = "ms) ";
const VALUES_START: &str = " [[";

impl Reader for Rails {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        if let Some(sql) = after_time(&line.text) {
            let finished = self.finish();
            let statement = looks_like_sql(sql).then(|| self.go_on(sql.to_string())).flatten();
            return finished.into_iter().chain(statement).collect();
        }
        match self.sql.take() {
            Some(sql) if !line.starts_entry() && (is_piece_of_sql(&line.text) || needs_more(&sql)) => {
                self.go_on(format!("{sql}\n{}", line.text)).into_iter().collect()
            }
            sql => {
                self.sql = sql;
                self.finish()
            }
        }
    }

    fn finish(&mut self) -> Vec<Statement> {
        let doubt = self.doubt.take();
        let statement = self.sql.take().map(|sql| Statement::without_values(&sql).with_doubt(doubt));
        statement.into_iter().collect()
    }

    fn is_in_statement(&self) -> bool {
        self.sql.is_some()
    }

    fn doubt(&mut self, doubt: Doubt) {
        if self.sql.is_some() {
            self.doubt.get_or_insert(doubt);
        }
    }
}

impl Rails {
    /// Returns the statement if its values are here. If not, the next line can have more of it.
    fn go_on(&mut self, sql: String) -> Option<Statement> {
        let Some(statement) = with_values(&sql) else {
            self.sql = Some(sql);
            return None;
        };
        Some(statement.with_doubt(self.doubt.take()))
    }
}

/// `SELECT 1` in `User Load (0.3ms)  SELECT 1`. It is not always a statement: `(0.1ms)  COMMIT`.
fn after_time(text: &str) -> Option<&str> {
    let (before, sql) = text.split_once(AFTER_TIME)?;
    let has_time = before.rsplit('(').next().is_some_and(|time| time.trim().parse::<f64>().is_ok());
    has_time.then_some(sql)
}

/// The values are the last thing in the line. A `[[` before them can be part of the statement.
fn with_values(sql: &str) -> Option<Statement> {
    sql.match_indices(VALUES_START).find_map(|(at, _)| {
        let Node::List(pairs) = literal::read_all(&sql[at..])? else {
            return None;
        };
        let values: Option<Vec<Value>> = pairs.into_iter().map(value_of_pair).collect();
        Some(Statement::new(&sql[..at], Values::Ordered(values?)))
    })
}

fn value_of_pair(pair: Node) -> Option<Value> {
    match pair {
        Node::List(mut pair) if pair.len() == 2 => pair.pop().map(described_value),
        _ => None,
    }
}

/// Rails writes `"<16 bytes of binary data>"` in place of the bytes.
fn described_value(node: Node) -> Value {
    match node {
        Node::Text(text) if text.starts_with('<') && text.ends_with(" bytes of binary data>") => Value::Missing,
        node => node.into_value(),
    }
}
