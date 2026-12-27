use super::Reader;
use crate::line::Line;
use crate::literal::{self, Node};
use crate::sql::looks_like_sql;
use crate::value::{Statement, Value, Values};

/// `User Load (0.3ms)  SELECT ... WHERE "id" = $1 LIMIT $2  [["id", 1], ["LIMIT", 1]]`
#[derive(Default)]
pub struct Rails;

const AFTER_TIME: &str = "ms) ";
const VALUES_START: &str = " [[";

impl Reader for Rails {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        let Some((before, sql)) = line.text.split_once(AFTER_TIME) else {
            return Vec::new();
        };
        let has_time = before.rsplit('(').next().is_some_and(|time| time.trim().parse::<f64>().is_ok());
        if !has_time || !looks_like_sql(sql) {
            return Vec::new();
        }
        vec![with_values(sql).unwrap_or_else(|| Statement::without_values(sql))]
    }

    fn finish(&mut self) -> Vec<Statement> {
        Vec::new()
    }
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
