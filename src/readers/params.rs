use super::Reader;
use crate::change::needs_more;
use crate::line::Line;
use crate::literal::{self, Node};
use crate::sql::{continues_sql, looks_like_sql, places_of};
use crate::value::{Doubt, Statement, Value, Values};

/// The logs of JavaScript, which all have the statement and then a list of values:
/// ```text
/// query: SELECT * FROM users WHERE id = $1 -- PARAMETERS: [42]
/// Query: select * from users where id = $1 -- params: [42]
/// Query: SELECT * FROM users WHERE id = $1
/// Params: [42]
/// { query: 'SELECT * FROM users WHERE id = $1', params: '[42]' }
/// ```
/// What Prisma prints by itself has no values: `prisma:query SELECT * FROM users WHERE id = $1`.
#[derive(Default)]
pub struct Params {
    sql: Option<String>,
    /// The statement before this one has no values yet, so the next ones can be of any of them.
    is_mixed: bool,
    doubt: Option<Doubt>,
}

const QUERY_MARKS: &[&str] =
    &["query: ", "query failed: ", "query error: ", "query is slow: ", "prisma:query ", "query:"];
const COMMENT_MARKS: &[&str] = &["-- parameters: ", "--parameters: ", "-- params: "];
const VALUE_MARKS: &[&str] = &["params:", "parameters:"];

impl Reader for Params {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        let text = line.text.as_str();
        if let Some((before, values)) = split_at(text, COMMENT_MARKS) {
            let before_it = if after_query_mark(before).is_some() { self.finish() } else { Vec::new() };
            return before_it.into_iter().chain(self.read_comment(before, values)).collect();
        }
        if let Some(after) = after_query_mark(text) {
            let finished = self.finish();
            let next = self.read_query(after);
            let sql = self.sql.as_deref().unwrap_or_default();
            self.is_mixed = finished.iter().any(|before| before.waits_for_values_before(sql));
            return finished.into_iter().chain(next).collect();
        }
        if self.sql.is_none() || text.trim().is_empty() {
            return Vec::new();
        }
        if let Some(values) = values_line(text) {
            self.doubt = self.doubt.or(self.is_mixed.then_some(Doubt::Mixed));
            return self.end_with(values).into_iter().collect();
        }
        match &mut self.sql {
            Some(sql) if goes_on_with(sql, text) && !line.starts_entry() => {
                sql.push('\n');
                sql.push_str(text);
                Vec::new()
            }
            _ => self.finish(),
        }
    }

    fn finish(&mut self) -> Vec<Statement> {
        let doubt = self.doubt.take();
        let sql = self.sql.take().filter(|sql| !sql.is_empty());
        sql.map(|sql| Statement::without_values(&sql).with_doubt(doubt)).into_iter().collect()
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

impl Params {
    /// The statement can start in this line, or some lines before it.
    fn read_comment(&mut self, before: &str, values: &str) -> Option<Statement> {
        let doubt = self.doubt.take();
        let sql = match (after_query_mark(before), self.sql.take()) {
            (Some(sql), _) => sql.to_string(),
            (None, Some(sql)) => format!("{sql}\n{before}"),
            (None, None) => before.to_string(),
        };
        looks_like_sql(&sql).then(|| Statement::new(&sql, listed_values(values, &sql)).with_doubt(doubt))
    }

    fn read_query(&mut self, after: &str) -> Option<Statement> {
        let after = after.trim_start();
        if !after.starts_with(['\'', '"', '`']) {
            if let Some((sql, values)) = split_at(after, &[" params: "]) {
                return looks_like_sql(sql).then(|| Statement::new(sql, listed_values(values, sql)));
            }
            // The statement can start in the next line.
            self.sql = Some(after.to_string()).filter(|sql| sql.is_empty() || looks_like_sql(sql));
            return None;
        }
        // An object that `console.log` or a logger has printed, in one line or in several.
        let (Node::Text(sql), rest) = quoted(after)? else {
            return None;
        };
        // `'delete from t' +` goes on in the next line, and half a statement is dangerous.
        if rest.trim_start().starts_with('+') {
            return None;
        }
        // Node.js cuts a long text: `'delete from t'... 120 more characters`.
        let sql = if rest.starts_with("...") { sql + " ..." } else { sql };
        self.sql = Some(sql).filter(|sql| looks_like_sql(sql));
        let (_, values) = split_at(rest, VALUE_MARKS)?;
        self.end_with(values)
    }

    fn end_with(&mut self, values: &str) -> Option<Statement> {
        let doubt = self.doubt.take();
        let sql = self.sql.take().filter(|sql| !sql.is_empty())?;
        let values = match quoted(values.trim_start()) {
            Some((Node::Text(inside), _)) => listed_values(&inside, &sql),
            _ => listed_values(values, &sql),
        };
        Some(Statement::new(&sql, values).with_doubt(doubt))
    }
}

fn goes_on_with(sql: &str, line: &str) -> bool {
    if sql.is_empty() {
        return looks_like_sql(line);
    }
    continues_sql(line) || needs_more(sql)
}

fn quoted(text: &str) -> Option<(Node, &str)> {
    let is_quoted = text.starts_with(['\'', '"']);
    literal::read(text).filter(|_| is_quoted)
}

/// The rest of a line such as `params: [42]`, but not of `const params: string[] = []`.
fn values_line(text: &str) -> Option<&str> {
    let (before, values) = split_at(text, VALUE_MARKS)?;
    before.trim_matches(|letter: char| !letter.is_alphabetic()).is_empty().then_some(values)
}

/// A list, or what the errors of Drizzle have: the values with commas, without quotes.
fn listed_values(text: &str, sql: &str) -> Values {
    if let Some((Node::List(nodes), _)) = literal::read(text).filter(|_| text.trim_start().starts_with('[')) {
        return Values::Ordered(nodes.into_iter().map(Node::into_value).collect());
    }
    Values::Ordered(if places_of(sql) == 0 { Vec::new() } else { joined_values(text.trim()) })
}

/// `42,Ann,{"a":1,"b":2}`: only a comma inside JSON can be told from the ones between values.
fn joined_values(text: &str) -> Vec<Value> {
    let mut values = Vec::new();
    let mut rest = text;
    loop {
        let json_length = match literal::read(rest) {
            Some((Node::Map(..) | Node::List(_), after)) => rest.len() - after.len(),
            _ => 0,
        };
        let end = rest[json_length..].find(',').map(|at| json_length + at);
        values.push(joined_value(&rest[..end.unwrap_or(rest.len())]));
        match end {
            Some(end) => rest = &rest[end + 1..],
            None => return values,
        }
    }
}

/// An empty text and a null look the same here: `a,,b`.
fn joined_value(text: &str) -> Value {
    match text {
        "" => Value::Missing,
        "true" => Value::boolean(true),
        "false" => Value::boolean(false),
        text => Value::guess(text),
    }
}

fn after_query_mark(text: &str) -> Option<&str> {
    let (before, after) = split_at(text, QUERY_MARKS)?;
    // `doctrine.DEBUG: Executing query: SELECT ...` is of Doctrine, which has its own reader.
    (!before.ends_with(".DEBUG: Executing ")).then_some(after)
}

/// Cuts at the first of the marks, in capitals or not.
fn split_at<'a>(text: &'a str, marks: &[&str]) -> Option<(&'a str, &'a str)> {
    let lower = text.to_ascii_lowercase();
    marks.iter().find_map(|mark| lower.find(mark).map(|at| (&text[..at], &text[at + mark.len()..])))
}
