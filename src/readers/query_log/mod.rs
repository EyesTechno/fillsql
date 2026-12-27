//! What `DB::getQueryLog()` of Laravel gives, in the forms in which PHP prints an array:
//! ```text
//! 0 => array:3 [
//!   "query" => "select * from "users" where "id" = ?"
//!   "bindings" => array:1 [
//!     0 => 7
//!   ]
//!   "time" => 0.17
//! ]
//! ```
//! This is `dump` and `dd`. The other files of this folder have the forms of `print_r`, `var_dump` and `var_export`.

use super::Reader;
use crate::line::Line;
use crate::literal::{self, Node};
use crate::object::statement_of;
use crate::sql::looks_like_sql;
use crate::value::{Doubt, Statement, Value, Values};

mod dump;
mod print_r;
mod var_dump;
mod var_export;

/// A piece of a printed array.
#[derive(Debug, PartialEq)]
enum Token {
    Key(String),
    Value(Value),
    /// An array or an object starts.
    Start,
    End,
}

/// One way of printing an array.
struct Form {
    /// Is this the first line of a statement?
    is_start: fn(&str) -> bool,
    /// Is the next line part of the last item, because a text with line breaks has not ended?
    goes_on: fn(item: &str, next: &str) -> bool,
    /// What an item has: one line, or several if there is a text with line breaks.
    tokens: fn(&str) -> Vec<Token>,
}

const FORMS: &[&Form] = &[&dump::DUMP, &dump::BUILDER, &print_r::PRINT_R, &var_dump::VAR_DUMP, &var_export::VAR_EXPORT];

const QUERY: &str = "query";
/// `DB::getRawQueryLog()` has the values in the statement.
const RAW_QUERY: &str = "raw_query";
const BINDINGS: &str = "bindings";
const DATE: &str = "date";

/// `Log::info('...', DB::getQueryLog())` and `response()->json(...)` write all the statements in one line.
const JSON_START: &str = "[{\"query\":";

/// A quote that nothing closes is not the start of a text: the rest of the log would be part of it.
const LONGEST_TEXT: usize = 100_000;

#[derive(Default)]
pub struct QueryLog {
    form: Option<&'static Form>,
    item: String,
    entry: Entry,
}

/// A statement of the log, while its lines come.
#[derive(Default)]
struct Entry {
    key: String,
    sql: Option<String>,
    values: Vec<Value>,
    /// How many arrays and objects are open, from the one that has the values.
    depth: usize,
    /// The only thing that matters of an object.
    date: Option<String>,
    doubt: Option<Doubt>,
}

impl Reader for QueryLog {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        let text = line.text.as_str();
        if let Some(at) = text.find(JSON_START) {
            return self.finish().into_iter().chain(read_json(&text[at..])).collect();
        }
        let is_new_entry = line.has_time();
        let can_go_on = !is_new_entry && self.item.len() < LONGEST_TEXT;
        if self.form.is_some_and(|form| can_go_on && (form.goes_on)(&self.item, text)) {
            self.item.push('\n');
            self.item.push_str(text);
            return Vec::new();
        }
        let mut statements = if is_new_entry { self.finish() } else { self.read_item() };
        if self.form.is_none() {
            self.form = FORMS.iter().find(|form| (form.is_start)(text)).copied();
        }
        if self.form.is_some() {
            self.item = text.to_string();
        }
        // The statement does not have to wait for the next line.
        if closes_array(text) {
            statements.extend(self.read_item());
        }
        statements
    }

    fn finish(&mut self) -> Vec<Statement> {
        let mut statements = self.read_item();
        self.form = None;
        statements.extend(std::mem::take(&mut self.entry).without_bindings());
        statements
    }

    fn is_in_statement(&self) -> bool {
        self.form.is_some()
    }

    fn doubt(&mut self, doubt: Doubt) {
        if self.form.is_some() {
            self.entry.doubt.get_or_insert(doubt);
        }
    }
}

impl QueryLog {
    fn read_item(&mut self) -> Vec<Statement> {
        let Some(form) = self.form else {
            return Vec::new();
        };
        let item = std::mem::take(&mut self.item);
        if item.trim().is_empty() {
            return Vec::new();
        }
        let tokens = (form.tokens)(&item);
        let statements = tokens.into_iter().filter_map(|token| self.entry.add(token)).collect();
        if !self.entry.is_open() {
            self.form = None;
        }
        statements
    }
}

impl Entry {
    /// Is there more to come? The statement can be in the line after its key.
    fn is_open(&self) -> bool {
        self.sql.is_some() || [QUERY, RAW_QUERY].contains(&self.key.as_str())
    }

    /// Returns the statement when it has all its values.
    fn add(&mut self, token: Token) -> Option<Statement> {
        match token {
            Token::Key(key) => {
                let is_next = self.depth == 0 && [QUERY, RAW_QUERY].contains(&key.as_str());
                let finished = if is_next { std::mem::take(self).without_bindings() } else { None };
                self.key = key;
                finished
            }
            Token::Value(value) => self.add_value(value),
            Token::Start => {
                self.depth += usize::from(self.depth > 0 || self.key == BINDINGS);
                None
            }
            Token::End => self.end_array(),
        }
    }

    fn add_value(&mut self, value: Value) -> Option<Statement> {
        match (self.depth, self.key.as_str(), value) {
            (0, QUERY, Value::Text(sql)) => self.sql = Some(sql),
            (0, RAW_QUERY, Value::Text(sql)) => {
                self.key.clear();
                return Some(Statement::new(&sql, Values::InPlace));
            }
            // The page of `dd` was copied with this array closed.
            (0, BINDINGS, _) => return std::mem::take(self).without_bindings(),
            (0, ..) => self.key.clear(),
            (1, _, value) => self.values.push(value),
            (_, DATE, Value::Text(date)) => self.date = literal::php_date(&date),
            _ => {}
        }
        None
    }

    fn end_array(&mut self) -> Option<Statement> {
        self.depth = self.depth.checked_sub(1)?;
        if self.depth == 1 {
            self.values.push(self.date.take().map_or(Value::Missing, Value::Text));
        }
        if self.depth > 0 {
            return None;
        }
        let entry = std::mem::take(self);
        Some(Statement::new(&entry.sql?, Values::Ordered(entry.values)).with_doubt(entry.doubt))
    }

    fn without_bindings(self) -> Option<Statement> {
        let sql = self.sql.filter(|sql| looks_like_sql(sql))?;
        Some(Statement::without_values(&sql).with_doubt(self.doubt))
    }
}

fn closes_array(text: &str) -> bool {
    text.trim_start().starts_with([']', ')', '}']) || text.ends_with("[]")
}

/// The bytes that are not UTF-8 are lost before they come here.
fn has_lost_bytes(text: &str) -> bool {
    text.contains(char::REPLACEMENT_CHARACTER)
}

fn read_json(text: &str) -> Vec<Statement> {
    let Some((Node::List(entries), _)) = literal::read(text) else {
        return Vec::new();
    };
    let statement = |entry: &Node| if let Node::Map(pairs, _) = entry { statement_of(pairs, &[QUERY]) } else { None };
    entries.iter().filter_map(statement).collect()
}
