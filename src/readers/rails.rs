use super::marked::Format;
use crate::literal::{self, Node};
use crate::value::{Statement, Value, Values};

/// `User Load (0.3ms)  SELECT ... WHERE "id" = $1 LIMIT $2  [["id", 1], ["LIMIT", 1]]`
///
/// A statement that the program wrote in several lines is in several lines here too.
pub const RAILS: Format = Format {
    after_mark,
    whole: |text| whole(text).into_iter().collect(),
    without_end: |sql| statement(sql, Vec::new()),
    has_end_mark: false,
};

const AFTER_TIME: &str = "ms) ";
const VALUES_START: &str = " [[";

/// With SQL Server, the values are in the statement too: `EXEC sp_executesql N'SELECT ... = @0', N'@0 int', @0 = 1`.
const WITH_VALUES: &str = "EXEC sp_executesql ";

/// `SELECT 1` in `User Load (0.3ms)  SELECT 1`. It is not always a statement: `(0.1ms)  COMMIT`.
fn after_mark(text: &str) -> Option<&str> {
    // The statement can start in the next line, and an editor can have taken out the spaces at the end of this one.
    let before_the_end = || text.strip_suffix(AFTER_TIME.trim_end()).map(|before| (before, ""));
    let (before, sql) = text.split_once(AFTER_TIME).or_else(before_the_end)?;
    let has_time = before.rsplit('(').next().is_some_and(|time| time.trim().parse::<f64>().is_ok());
    has_time.then_some(sql)
}

/// The values are the last thing in the line. A `[[` before them can be part of the statement.
fn whole(sql: &str) -> Option<Statement> {
    sql.match_indices(VALUES_START).find_map(|(at, _)| {
        let Node::List(pairs) = literal::read_all(&sql[at..])? else {
            return None;
        };
        let values: Option<Vec<Value>> = pairs.into_iter().map(value_of_pair).collect();
        Some(Statement { is_end_known: true, ..statement(&sql[..at], values?) })
    })
}

fn statement(sql: &str, values: Vec<Value>) -> Statement {
    if sql.trim_start().starts_with(WITH_VALUES) {
        return Statement::in_place(sql);
    }
    Statement { values: Values::Ordered(values), ..Statement::without_values(sql) }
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
