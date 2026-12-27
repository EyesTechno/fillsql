use super::marked::Format;
use crate::sql::{count_places, split};
use crate::value::{Doubt, Statement, Value, Values};

/// `Name:, ..., QuerySize:1, BatchSize:0, Query:["select ... where id = ?"], Params:[(42)]`, or with `Params` in the next
/// line. A batch has several rows: `Params:[(1,Ann),(2,Bob)]`.
pub const DATASOURCE_PROXY: Format = Format { after_mark, whole, without_end, has_end_mark: true };

const PARAMS: &str = "Params:[";

fn after_mark(text: &str) -> Option<&str> {
    let (header, sql) = text.split_once("Query:[\"")?;
    // With more than one statement, nothing says which values are of each one.
    let has_one_statement = header.split_once("QuerySize:").map_or(true, |(_, size)| size.starts_with("1,"));
    has_one_statement.then_some(sql)
}

fn whole(text: &str) -> Vec<Statement> {
    let parts = text.trim_end().strip_suffix(']').and_then(|text| text.rsplit_once(PARAMS));
    let sql = parts.and_then(|(sql, _)| sql.trim_end_matches([' ', ',', '\n']).strip_suffix("\"]"));
    let (Some(sql), Some((_, params))) = (sql, parts) else {
        return Vec::new();
    };
    let Some(params) = params.strip_prefix('(').and_then(|params| params.strip_suffix(')')) else {
        return vec![Statement::new(sql, Values::Ordered(Vec::new()))];
    };
    let places = count_places(&split(sql, &Values::Ordered(Vec::new())));
    let rows: Vec<Vec<Value>> = params.split("),(").map(|row| values_of(row, places)).collect();
    // A `),(` can be part of a value.
    let rows = if rows.iter().all(|row| row.len() == places) { rows } else { vec![values_of(params, places)] };
    rows.into_iter().map(|row| Statement::new(sql, Values::Ordered(row))).collect()
}

/// The values have no quotes. If one of them has a comma, there are more of them than places, and nothing is filled.
fn values_of(row: &str, places: usize) -> Vec<Value> {
    match places {
        0 => Vec::new(),
        1 => vec![value_of(row)],
        _ => row.split(',').map(value_of).collect(),
    }
}

/// A value of Java that the log has without quotes.
pub fn value_of(text: &str) -> Value {
    match text {
        "null" => Value::Null,
        "true" => Value::boolean(true),
        "false" => Value::boolean(false),
        null if null.starts_with("NULL(") && null.ends_with(')') => Value::Null,
        // Java writes an array as its type and a number: `[B@70d21742`.
        array if array.starts_with('[') && array.contains('@') => Value::Missing,
        text => Value::guess(text),
    }
}

fn without_end(sql: &str) -> Statement {
    Statement::without_values(sql.trim_end().trim_end_matches("\"]")).with_doubt(Some(Doubt::Interrupted))
}
