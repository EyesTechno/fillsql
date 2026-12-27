use super::{Reader, LONGEST_TEXT};
use crate::line::Line;
use crate::sql::{self, continues_sql, looks_like_sql};
use crate::value::{is_number, Doubt, Statement, Value, Values};

/// ```text
/// ==>  Preparing: select * from users where id = ? and name = ?
/// ==> Parameters: 42(Integer), Ann(String)
/// ```
#[derive(Default)]
pub struct MyBatis {
    prepared: Vec<Prepared>,
    /// The last line was part of the newest statement.
    is_in_statement: bool,
    /// Values that go on in the next line, because one of them has a line break.
    unfinished: Option<(String, String)>,
}

struct Prepared {
    thread: String,
    sql: String,
    has_run: bool,
    doubt: Option<Doubt>,
}

const PREPARING: &str = "Preparing:";
const PARAMETERS: &str = "Parameters:";
const RESULT: &str = "<==";
const NUMBER_TYPES: &[&str] =
    &["Integer", "Long", "Short", "Byte", "BigDecimal", "BigInteger", "Double", "Float", "AtomicInteger", "AtomicLong"];

impl Reader for MyBatis {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        if let Some((_, sql)) = line.text.split_once(PREPARING) {
            let thread = line.thread_before(PREPARING);
            let finished = self.take(&thread);
            // Without the names of the threads, the values that come now can be those of the statement before.
            let is_other = |before: &Statement| before.sql != sql.trim();
            let is_mixed = thread.is_empty() && finished.as_ref().is_some_and(is_other);
            self.is_in_statement = looks_like_sql(sql);
            if self.is_in_statement {
                let doubt = is_mixed.then_some(Doubt::Mixed);
                self.prepared.push(Prepared { thread, sql: sql.trim().to_string(), has_run: false, doubt });
            }
            return finished.into_iter().collect();
        }
        if self.go_on(line) {
            return Vec::new();
        }
        if let Some((_, values)) = line.text.split_once(PARAMETERS) {
            return self.read_values(line.thread_before(PARAMETERS), values.trim_start().to_string());
        }
        let can_go_on = |values: &str| !line.has_time() && values.len() < LONGEST_TEXT;
        match self.unfinished.take() {
            Some((thread, values)) if can_go_on(&values) && !line.text.starts_with(RESULT) => {
                self.read_values(thread, format!("{values}\n{}", line.text))
            }
            _ => Vec::new(),
        }
    }

    fn finish(&mut self) -> Vec<Statement> {
        let waiting = self.prepared.drain(..).filter(|prepared| !prepared.has_run);
        waiting.map(Prepared::without_values).collect()
    }

    fn is_in_statement(&self) -> bool {
        self.is_in_statement
    }

    fn doubt(&mut self, doubt: Doubt) {
        for prepared in &mut self.prepared {
            prepared.doubt.get_or_insert(doubt);
        }
    }
}

impl Prepared {
    fn without_values(self) -> Statement {
        Statement::without_values(&self.sql).with_doubt(self.doubt)
    }
}

impl MyBatis {
    /// The statement that this thread was preparing, if its values never came.
    fn take(&mut self, thread: &str) -> Option<Statement> {
        let at = self.prepared.iter().position(|prepared| prepared.thread == thread)?;
        let prepared = self.prepared.remove(at);
        (!prepared.has_run).then(|| prepared.without_values())
    }

    /// MyBatis writes a statement in one line, but what copies the log can cut it in several.
    fn go_on(&mut self, line: &Line) -> bool {
        let is_end = line.starts_entry() || line.text.contains(PARAMETERS) || !continues_sql(&line.text);
        self.is_in_statement &= !is_end;
        if let Some(prepared) = self.prepared.last_mut().filter(|_| self.is_in_statement) {
            prepared.sql.push('\n');
            prepared.sql.push_str(&line.text);
        }
        self.is_in_statement
    }

    /// A batch has one statement and several lines with values, so the statement stays.
    fn read_values(&mut self, thread: String, text: String) -> Vec<Statement> {
        let own = self.prepared.iter().position(|prepared| prepared.thread == thread);
        // Someone can have cut the start of one of the two lines. With only one statement there is no doubt.
        let Some(at) = own.or((self.prepared.len() == 1).then_some(0)) else {
            return Vec::new();
        };
        let prepared = &mut self.prepared[at];
        if own.is_none() && !thread.is_empty() && !prepared.thread.is_empty() {
            prepared.doubt.get_or_insert(Doubt::Mixed);
        }
        let places = sql::count_places(&sql::split(&prepared.sql, &Values::Ordered(Vec::new())));
        let values = split_values(&text);
        if values.len() < places && !text.is_empty() && !ends_value(&text) {
            self.unfinished = Some((thread, text));
            return Vec::new();
        }
        prepared.has_run = true;
        let values = Values::Ordered(values.iter().map(|value| typed_value(value)).collect());
        vec![Statement::new(&prepared.sql, values).with_doubt(prepared.doubt)]
    }
}

/// A value can have `, ` in it, so only the one after a type or after `null` ends a value.
fn split_values(text: &str) -> Vec<&str> {
    let mut values = Vec::new();
    let mut start = 0;
    for (at, separator) in text.match_indices(", ") {
        if ends_value(&text[start..at]) {
            values.push(&text[start..at]);
            start = at + separator.len();
        }
    }
    if start < text.trim_end().len() {
        values.push(text[start..].trim_end());
    }
    values
}

/// `42(Integer)` or `null`
fn ends_value(text: &str) -> bool {
    text.trim_end() == "null" || type_of(text.trim_end()).is_some()
}

/// The value and the simple name of its Java class: `byte[]`, `LocalDateTime` or `Type$Inner`.
fn type_of(text: &str) -> Option<(&str, &str)> {
    let (value, name) = text.strip_suffix(')')?.rsplit_once('(')?;
    let is_name = name.starts_with(|letter: char| letter.is_ascii_alphabetic())
        && name.chars().all(|letter| letter.is_ascii_alphanumeric() || "_$[]".contains(letter));
    is_name.then_some((value, name))
}

fn typed_value(text: &str) -> Value {
    match type_of(text) {
        None if text == "null" => Value::Null,
        None => Value::Missing,
        Some((value, "Boolean")) => Value::boolean(value == "true"),
        Some((value, name)) if NUMBER_TYPES.contains(&name) && is_number(value) => Value::Bare(value.to_string()),
        // The log only has the address of the bytes: `[B@1b2c3d(byte[])`.
        Some((_, name)) if name.ends_with(']') || name.contains("InputStream") => Value::Missing,
        Some((value, _)) => Value::Text(value.to_string()),
    }
}
