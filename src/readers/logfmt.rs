use super::Reader;
use crate::line::Line;
use crate::literal::{self, Node};
use crate::sql::looks_like_sql;
use crate::value::{Doubt, Statement, Value, Values};

/// The loggers that write `key=value`, which the drivers of Go and Rust use:
/// ```text
/// INF Query args=["Ann",42] module=pgx sql="select * from users where name = $1 and id = $2"
/// DEBUG sqlx::query: summary="SELECT * FROM users …" db.statement="\n\nSELECT * FROM users\n" rows_returned=1
/// ```
/// The one of sqlx never has the values.
#[derive(Default)]
pub struct Logfmt;

/// sqlx writes a short statement only as its summary.
const SQL_KEYS: &[&str] = &[" sql=\"", " db.statement=\"", " summary=\""];
const VALUES_KEY: &str = " args=[";

/// pgx cuts long values: `abc (truncated 120 bytes)`.
const CUT_MARK: &str = " (truncated ";

impl Reader for Logfmt {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        let sql = SQL_KEYS.iter().find_map(|key| {
            let at = line.text.find(key)? + key.len() - 1;
            match literal::read(&line.text[at..])? {
                (Node::Text(sql), _) if looks_like_sql(first_line_of_sql(&sql)) => Some(sql),
                _ => None,
            }
        });
        let statement = sql.map(|sql| Statement::new(&sql, Values::Ordered(values_in(&line.text))));
        statement.into_iter().collect()
    }

    fn finish(&mut self) -> Vec<Statement> {
        Vec::new()
    }

    fn is_in_statement(&self) -> bool {
        false
    }

    fn doubt(&mut self, _: Doubt) {}
}

/// sqlc writes `-- name: InsertEvent :one` before each statement.
fn first_line_of_sql(sql: &str) -> &str {
    crate::sql::without_first_comments(sql)
}

fn values_in(text: &str) -> Vec<Value> {
    let list = text.find(VALUES_KEY).and_then(|at| literal::read(&text[at + VALUES_KEY.len() - 1..]));
    match list {
        Some((Node::List(nodes), _)) => nodes.into_iter().map(value_of).collect(),
        _ => Vec::new(),
    }
}

/// An object is how a type of the program looks as JSON, and the database got something else.
fn value_of(node: Node) -> Value {
    match node {
        Node::Map(..) => Value::Missing,
        node => match node.into_value() {
            Value::Text(text) if text.contains(CUT_MARK) => Value::Missing,
            value => value,
        },
    }
}
