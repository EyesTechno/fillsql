use super::Reader;
use crate::line::Line;
use crate::literal::{self, Node};
use crate::sql::looks_like_sql;
use crate::value::{Doubt, Statement, Values};

/// A statement and its values, as Python prints the two together:
/// ```text
/// DEBUG:peewee:('SELECT "t1"."id" FROM "users" AS "t1" WHERE ("t1"."name" = ?)', ['Ann'])
/// ```
#[derive(Default)]
pub struct Peewee;

/// A line of a program, `cursor.execute('SELECT ...', (1,))`, has a letter before the parenthesis.
const BEFORE: &[char] = &[' ', ':', '|', '\t'];

impl Reader for Peewee {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        let starts = line.text.match_indices('(').map(|(at, _)| line.text.split_at(at));
        let pairs = starts.filter(|(before, pair)| {
            (before.is_empty() || before.ends_with(BEFORE)) && pair[1..].starts_with(['\'', '"'])
        });
        pairs.filter_map(|(_, pair)| read_pair(pair)).take(1).collect()
    }

    fn finish(&mut self) -> Vec<Statement> {
        Vec::new()
    }

    fn is_in_statement(&self) -> bool {
        false
    }

    fn doubt(&mut self, _: Doubt) {}
}

fn read_pair(text: &str) -> Option<Statement> {
    // Something can follow in the same line: `|`, or the output of another thread.
    let Node::Tuple(nodes) = literal::read(text)?.0 else {
        return None;
    };
    let [Node::Text(sql), values] = &nodes[..] else {
        return None;
    };
    let values = match values {
        Node::List(values) | Node::Tuple(values) => values.iter().cloned().map(Node::into_value).collect(),
        Node::Bare(none) if none == "None" => Vec::new(),
        _ => return None,
    };
    looks_like_sql(sql).then(|| Statement::new(sql, Values::Ordered(values)))
}
