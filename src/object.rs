//! Takes the values of a statement out of what a program has printed: a list, or an object with a key for each one.

use crate::literal::{self, Node};
use crate::sql::{looks_like_sql, without_first_comments};
use crate::value::{Statement, Value, Values};

const VALUE_KEYS: &[&str] = &["bindings", "params", "parameters", "args", "values"];

/// pgx cuts long values: `abc (truncated 120 bytes)`.
const CUT_MARK: &str = " (truncated ";

/// The statement of an object that has it in one key, with its values in another.
pub fn statement_of(pairs: &[(Node, Node)], sql_keys: &[&str]) -> Option<Statement> {
    let mut sql = None;
    let mut values = Values::Ordered(Vec::new());
    for (key, value) in pairs {
        match (key.name()?, value) {
            (key, Node::Text(text)) if sql_keys.contains(&key) => sql = Some(text),
            ("args", Node::List(nodes)) => values = Values::Ordered(values_of_pgx(nodes)),
            (key, value) if VALUE_KEYS.contains(&key) => values = values_of(value.clone()).unwrap_or(values),
            _ => {}
        }
    }
    sql.filter(|sql| looks_like_sql(without_first_comments(sql))).map(|sql| Statement::new(sql, values))
}

/// An object is how a type of the program looks as JSON, and the database got something else.
pub fn values_of_pgx(nodes: &[Node]) -> Vec<Value> {
    let value_of = |node: &Node| match node.clone() {
        Node::Map(..) => Value::Missing,
        node => match node.into_value() {
            Value::Text(text) if text.contains(CUT_MARK) => Value::Missing,
            value => value,
        },
    };
    nodes.iter().map(value_of).collect()
}

pub fn values_of(node: Node) -> Option<Values> {
    match node {
        Node::List(nodes) => Some(Values::Ordered(nodes.into_iter().map(Node::into_value).collect())),
        Node::Map(pairs, _) => {
            let named = pairs.into_iter().map(|(name, value)| Some((name.into_name()?, value.into_value())));
            let named: Vec<_> = named.collect::<Option<_>>()?;
            // PHP counts them from 1: `{"1":"Ann","2":5}`.
            let are_numbers = named.iter().all(|(name, _)| name.parse::<usize>().is_ok());
            Some(if are_numbers {
                Values::Ordered(named.into_iter().map(|(_, value)| value).collect())
            } else {
                let without_mark = |(name, value): (String, _)| (name.trim_start_matches(':').to_string(), value);
                Values::Named(named.into_iter().map(without_mark).collect())
            })
        }
        // Prisma writes the list as a text: `"[42]"`.
        Node::Text(text) => literal::read_all(&text).filter(|node| matches!(node, Node::List(_))).and_then(values_of),
        _ => None,
    }
}
