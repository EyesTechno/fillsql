//! Takes the values of a statement out of what a program has printed: a list, or an object with a key for each one.

use crate::literal::Node;
use crate::sql::looks_like_sql;
use crate::value::{Statement, Values};

const VALUE_KEYS: &[&str] = &["bindings", "params", "parameters", "args", "values"];

/// The statement of an object that has it in `sql`, with its values in another key.
pub fn statement_of(pairs: Vec<(Node, Node)>) -> Option<Statement> {
    let mut sql = None;
    let mut values = Values::Ordered(Vec::new());
    for (key, value) in pairs {
        match (key.into_name()?.as_str(), value) {
            ("sql", Node::Text(text)) => sql = Some(text),
            (key, value) if VALUE_KEYS.contains(&key) => values = values_of(value).unwrap_or(values),
            _ => {}
        }
    }
    sql.filter(|sql| looks_like_sql(sql)).map(|sql| Statement::new(&sql, values))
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
        _ => None,
    }
}
