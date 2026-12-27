//! Statements whose values come after them, each one in its own line, as the frameworks of Java write them.

use crate::sql;
use crate::value::{Doubt, Statement, Value, Values};

/// A statement that waits for its values.
pub struct Open {
    pub thread: String,
    pub source: Source,
    pub sql: String,
    pub doubt: Option<Doubt>,
    values: Vec<Value>,
    has_run: bool,
    /// The thread of its first value.
    binder: Option<String>,
}

/// A statement of a logger can have the name of its thread, and one that was only printed cannot.
#[derive(Clone, Copy, PartialEq)]
pub enum Source {
    Logger,
    Console,
}

pub struct Binding {
    pub position: usize,
    pub value: Value,
}

/// Adds a statement. The one of this thread before it will not get more values, so it is returned.
pub fn open_statement(all: &mut Vec<Open>, thread: String, source: Source, sql: &str) -> Option<Statement> {
    let before = all.iter().position(|open| open.thread == thread && open.source == source);
    let finished = before.and_then(|at| all.remove(at).finished());
    // Without the names of the threads, the values that come now can be those of the statement before.
    let has_no_values = |before: &Statement| before.values == Values::Ordered(Vec::new());
    let is_mixed = thread.is_empty() && finished.as_ref().is_some_and(has_no_values);
    all.push(Open {
        thread,
        source,
        sql: sql.trim().to_string(),
        doubt: is_mixed.then_some(Doubt::Mixed),
        values: Vec::new(),
        has_run: false,
        binder: None,
    });
    finished
}

impl Open {
    pub fn places(&self) -> usize {
        sql::count_places(&sql::split(&self.sql, &Values::Ordered(Vec::new())))
    }

    pub fn add_line(&mut self, text: &str) {
        if !self.sql.is_empty() {
            self.sql.push('\n');
        }
        self.sql.push_str(text);
    }

    /// Returns the statement when it has its last value. A batch then starts again with the first one.
    pub fn bind(&mut self, thread: String, binding: Binding) -> Option<Statement> {
        let places = self.places();
        if *self.binder.get_or_insert_with(|| thread.clone()) != thread {
            self.doubt.get_or_insert(Doubt::Mixed);
        }
        if self.has_run && binding.position == 0 {
            self.values.clear();
            self.has_run = false;
        }
        if self.values.len() <= binding.position {
            self.values.resize(binding.position + 1, Value::Missing);
        }
        self.values[binding.position] = binding.value;
        self.has_run = binding.position + 1 == places;
        self.has_run.then(|| self.statement(places))
    }

    fn statement(&self, places: usize) -> Statement {
        if self.values.is_empty() {
            // Without values, it does not matter whose they are.
            let doubt = self.doubt.filter(|doubt| *doubt != Doubt::Mixed);
            return Statement::without_values(&self.sql).with_doubt(doubt);
        }
        let mut values = self.values.clone();
        if values.len() < places {
            values.resize(places, Value::Missing);
        }
        Statement::new(&self.sql, Values::Ordered(values)).with_doubt(self.doubt)
    }

    /// The statement, if it did not get its last value and so nobody has it yet.
    pub fn finished(self) -> Option<Statement> {
        let is_empty = self.sql.trim().is_empty();
        (!self.has_run && !is_empty).then(|| self.statement(self.places()))
    }
}

const MONTHS: &[&str] = &["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// `Thu May 24 17:00:30 CST 2018`, which databases do not read, is `2018-05-24 17:00:30`.
pub fn java_date(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split(' ').collect();
    let [_, month, day, time, _, year] = words[..] else {
        return None;
    };
    let month = MONTHS.iter().position(|name| *name == month)? + 1;
    let is_date = time.len() == 8 && time.contains(':') && year.parse::<u16>().is_ok() && day.parse::<u8>().is_ok();
    is_date.then(|| format!("{year}-{month:02}-{day} {time}"))
}
