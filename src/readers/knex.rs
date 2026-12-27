use super::debug_time::without_debug_time;
use super::Reader;
use crate::line::Line;
use crate::literal::{self, Node};
use crate::object::statement_of;
use crate::sql::{continues_sql, looks_like_sql};
use crate::value::{Doubt, Statement, Values};

/// What Knex gives to its `query` event and prints with `debug: true`, and its lines with `DEBUG=knex:*`:
/// ```text
/// {
///   method: 'select',
///   bindings: [ 42 ],
///   sql: 'select * from users where id = ?'
/// }
///   knex:query select * from users where id = ? undefined +2ms
///   knex:bindings [ 42 ] undefined +0ms
/// ```
#[derive(Default)]
pub struct Knex {
    /// An object that has no end yet, and how many lines it has.
    object: Option<(String, usize)>,
    sql: Option<String>,
    /// The statement before this one has no values yet, so the next ones can be of any of them.
    is_mixed: bool,
    doubt: Option<Doubt>,
}

/// A brace that nothing closes is not the start of an object.
const LONGEST_OBJECT: usize = 500;
const LOGGER: &str = "knex:";
const QUERY: &str = "knex:query ";
const BINDINGS: &str = "knex:bindings ";

impl Reader for Knex {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        let mut statements: Vec<Statement> = self.read_object(&line.text).into_iter().collect();
        if let Some((_, sql)) = line.text.split_once(QUERY) {
            let before = self.finish();
            let sql = without_transaction(sql);
            self.is_mixed = before.iter().any(|before| before.waits_for_values_before(sql));
            self.sql = Some(sql.to_string()).filter(|sql| looks_like_sql(sql));
            statements.extend(before);
        } else if let Some((_, bindings)) = line.text.split_once(BINDINGS) {
            statements.extend(self.end_with(bindings));
        } else if let Some(sql) = &mut self.sql {
            if continues_sql(&line.text) && !line.starts_entry() && !line.text.contains(LOGGER) {
                *sql = format!("{sql}\n{}", without_transaction(&line.text));
            } else {
                statements.extend(self.finish());
            }
        }
        statements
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

impl Knex {
    fn read_object(&mut self, text: &str) -> Option<Statement> {
        let (object, lines) = match self.object.take() {
            Some((object, lines)) => (format!("{object}\n{text}"), lines + 1),
            None => (text[start_of_object(text)?..].to_string(), 1),
        };
        // Only a line with a brace can be the last one.
        let node = if text.contains('}') { literal::read(&object).map(|(node, _)| node) } else { None };
        match node {
            Some(Node::Map(pairs, _)) => statement_of(&pairs, sql_keys(&pairs)),
            _ => {
                self.object = Some((object, lines)).filter(|(_, lines)| *lines < LONGEST_OBJECT);
                None
            }
        }
    }

    fn end_with(&mut self, bindings: &str) -> Option<Statement> {
        let values = match literal::read(bindings) {
            Some((Node::List(nodes), _)) => nodes.into_iter().map(Node::into_value).collect(),
            _ => Vec::new(),
        };
        let doubt = self.doubt.take().or(self.is_mixed.then_some(Doubt::Mixed));
        Some(Statement::new(&self.sql.take()?, Values::Ordered(values)).with_doubt(doubt))
    }
}

/// `{`, or `query: {`, where the name says what a program is printing.
fn start_of_object(text: &str) -> Option<usize> {
    let at = text.find('{')?;
    let name = text[..at].trim();
    let is_name = |name: &str| name.chars().all(|letter| letter.is_alphanumeric() || letter == '_');
    (name.is_empty() || name.strip_suffix(':').is_some_and(is_name)).then_some(at)
}

/// As JSON in several lines, the query log of Laravel has the statement in `query` and its values in `bindings`. The
/// `query` of Prisma, with its `params`, has another reader.
fn sql_keys(pairs: &[(Node, Node)]) -> &'static [&'static str] {
    let has_bindings = pairs.iter().any(|(key, _)| key.name() == Some("bindings"));
    if has_bindings {
        &["sql", "query"]
    } else {
        &["sql"]
    }
}

/// `debug` writes the name of the transaction, or `undefined`, and a time after the statement.
fn without_transaction(text: &str) -> &str {
    let text = without_debug_time(text);
    let is_transaction = |word: &str| word == "undefined" || word.starts_with("trx");
    text.rsplit_once(' ').filter(|(_, last)| is_transaction(last)).map_or(text, |(sql, _)| sql)
}
