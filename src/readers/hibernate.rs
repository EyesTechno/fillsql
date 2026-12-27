use super::{Reader, LONGEST_TEXT};
use crate::line::Line;
use crate::sql::{self, continues_sql, looks_like_sql};
use crate::value::{is_number, Doubt, Statement, Value, Values};

/// ```text
/// DEBUG [main] org.hibernate.SQL : select * from users where id = ?
/// TRACE [main] o.h.type.descriptor.sql.BasicBinder : binding parameter [1] as [BIGINT] - [42]
/// TRACE [main] org.hibernate.orm.jdbc.bind : binding parameter (1:BIGINT) <- [42]
/// ```
/// `show_sql` prints the statement too, after `Hibernate: ` and without the thread.
#[derive(Default)]
pub struct Hibernate {
    open: Vec<Open>,
    /// The last lines were part of the newest statement.
    is_in_statement: bool,
    /// A value with a line break, which goes on in the next line.
    unfinished: Option<(String, String)>,
    /// The last statement that ended, to know its copy.
    last_text: Option<(String, Source)>,
}

/// A statement that waits for its values.
struct Open {
    thread: String,
    source: Source,
    sql: String,
    values: Vec<Value>,
    has_run: bool,
    /// The thread of its first value.
    binder: Option<String>,
    doubt: Option<Doubt>,
}

#[derive(Clone, Copy, PartialEq)]
enum Source {
    Logger,
    Console,
}

struct Binding {
    position: usize,
    value: Value,
}

const LOGGERS: &[&str] = &["org.hibernate.SQL", "o.h.SQL", "o.hibernate.SQL", "org.hib.SQL"];
const CONSOLE: &str = "Hibernate:";
/// With `highlight_sql`.
const CONSOLE_WITH_COLOURS: &str = "[Hibernate]";
const BINDING: &str = "binding parameter ";
const TIME_UNITS: &[&str] = &["ns", "us", "µs", "ms", "s"];
const NUMBER_TYPES: &[&str] =
    &["BIGINT", "INTEGER", "SMALLINT", "TINYINT", "NUMERIC", "DECIMAL", "DOUBLE", "FLOAT", "REAL"];
const BINARY_TYPES: &[&str] = &["VARBINARY", "BINARY", "LONGVARBINARY", "BLOB"];

impl Reader for Hibernate {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        let can_go_on = |text: &str| !line.has_time() && text.len() < LONGEST_TEXT;
        if let Some((thread, text)) = self.unfinished.take().filter(|(_, text)| can_go_on(text)) {
            return self.bind(thread, format!("{text}\n{}", line.text)).into_iter().collect();
        }
        if let Some((_, binding)) = line.text.split_once(BINDING) {
            let finished = self.end_statement();
            let bound = self.bind(line.thread_before(BINDING), binding.to_string());
            return finished.into_iter().chain(bound).collect();
        }
        if let Some((thread, source, sql)) = start_of_statement(line) {
            let mut finished: Vec<Statement> = self.end_statement().into_iter().collect();
            if sql.trim().is_empty() || looks_like_sql(sql) {
                finished.extend(self.open_statement(thread, source, sql));
            }
            return finished;
        }
        if !self.is_in_statement {
            return Vec::new();
        }
        let is_first_line = self.open.last().is_some_and(|open| open.sql.is_empty());
        // The driver of SQLite prints each statement again, with its time.
        let is_copy = has_time_taken(&line.text) && looks_like_sql(&line.text);
        if (continues_sql(&line.text) || is_first_line) && !line.starts_entry() && !is_copy {
            self.go_on(&line.text);
            return Vec::new();
        }
        self.end_statement().into_iter().collect()
    }

    fn finish(&mut self) -> Vec<Statement> {
        let ended = self.end_statement();
        ended.into_iter().chain(self.open.drain(..).filter_map(Open::finished)).collect()
    }

    fn is_in_statement(&self) -> bool {
        self.is_in_statement
    }

    fn doubt(&mut self, doubt: Doubt) {
        for open in &mut self.open {
            open.doubt.get_or_insert(doubt);
        }
    }
}

impl Hibernate {
    /// The statement of this thread before this one will not get more values.
    fn open_statement(&mut self, thread: String, source: Source, sql: &str) -> Option<Statement> {
        let before = self.open.iter().position(|open| open.thread == thread && open.source == source);
        let finished = before.and_then(|at| self.open.remove(at).finished());
        // Without the names of the threads, the values that come now can be those of the statement before.
        let has_no_values = |before: &Statement| before.values == Values::Ordered(Vec::new());
        let is_mixed = thread.is_empty() && finished.as_ref().is_some_and(has_no_values);
        self.open.push(Open {
            thread,
            source,
            sql: sql.trim().to_string(),
            values: Vec::new(),
            has_run: false,
            binder: None,
            doubt: is_mixed.then_some(Doubt::Mixed),
        });
        self.is_in_statement = true;
        finished
    }

    fn go_on(&mut self, text: &str) {
        if let Some(open) = self.open.last_mut() {
            if !open.sql.is_empty() {
                open.sql.push('\n');
            }
            open.sql.push_str(text);
        }
    }

    /// The newest statement has all its text. If it is the copy of another one, only one of them stays.
    fn end_statement(&mut self) -> Option<Statement> {
        if !std::mem::take(&mut self.is_in_statement) {
            return None;
        }
        let mut newest = self.open.pop()?;
        newest.sql.truncate(without_time_taken(&newest.sql).len());
        let text = normal_text(&newest.sql);
        let copied = self.last_text.take().filter(|(last, source)| *last == text && *source != newest.source);
        if copied.is_none() {
            self.last_text = Some((text, newest.source));
        } else if newest.source == Source::Console || newest.places() == 0 {
            return None;
        } else {
            // The logger has the thread, so its copy is the one that will find its values.
            self.open.retain(|open| open.source == Source::Logger);
        }
        if newest.places() == 0 {
            return newest.finished();
        }
        self.open.push(newest);
        None
    }

    fn bind(&mut self, thread: String, text: String) -> Option<Statement> {
        if !text.trim_end().ends_with([']', '>']) && text.contains(['-', '<']) {
            self.unfinished = Some((thread, text));
            return None;
        }
        let binding = read_binding(&text)?;
        let is_own = |open: &Open| open.source == Source::Logger && open.thread == thread;
        let own = self.open.iter().rposition(is_own);
        let at = own.or_else(|| self.open.iter().rposition(|open| open.source == Source::Console))?;
        self.open[at].bind(thread, binding)
    }
}

impl Open {
    fn places(&self) -> usize {
        sql::count_places(&sql::split(&self.sql, &Values::Ordered(Vec::new())))
    }

    /// Returns the statement when it has its last value. A batch then starts again with the first one.
    fn bind(&mut self, thread: String, binding: Binding) -> Option<Statement> {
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

    fn finished(self) -> Option<Statement> {
        let is_empty = self.sql.trim().is_empty();
        (!self.has_run && !is_empty).then(|| self.statement(self.places()))
    }
}

fn start_of_statement(line: &Line) -> Option<(String, Source, &str)> {
    for logger in LOGGERS {
        if let Some(sql) = line.message_after(logger) {
            return Some((line.thread_around(logger), Source::Logger, sql));
        }
    }
    // `NHibernate:` is another program.
    let after_mark = line.text.split_once(CONSOLE).filter(|(before, _)| !before.ends_with('N')).map(|(_, sql)| sql);
    let sql = after_mark.or_else(|| line.text.trim_start().strip_prefix(CONSOLE_WITH_COLOURS))?;
    Some((String::new(), Source::Console, sql))
}

fn has_time_taken(text: &str) -> bool {
    without_time_taken(text).len() < text.trim_end().len()
}

/// `select 1 (52000 ns)` is `select 1`.
fn without_time_taken(text: &str) -> &str {
    let split = || text.trim_end().strip_suffix(')')?.rsplit_once(" (");
    let is_time = |time: &str| {
        let number = TIME_UNITS.iter().find_map(|unit| time.strip_suffix(unit));
        number.is_some_and(|number| is_number(number.trim_end()))
    };
    split().filter(|(_, time)| is_time(time)).map_or(text, |(sql, _)| sql.trim_end())
}

fn normal_text(sql: &str) -> String {
    sql.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `[1] as [VARCHAR] - [abc]`, `(1:VARCHAR) <- [abc]` or `[1] as [BIGINT] - <null>`
fn read_binding(text: &str) -> Option<Binding> {
    let inside = text.strip_prefix(['[', '('])?;
    let digits = inside.find(|letter: char| !letter.is_ascii_digit())?;
    let position = inside[..digits].parse::<usize>().ok()?.checked_sub(1)?;
    let (kind, value) = match inside[digits..].strip_prefix(':') {
        Some(rest) => rest.split_once(") <- ")?,
        None => inside[digits..].strip_prefix("] as [")?.split_once("] - ")?,
    };
    let value = value.trim_end();
    let value = value.strip_prefix('[').and_then(|value| value.strip_suffix(']')).unwrap_or(value);
    Some(Binding { position, value: typed_value(kind, value) })
}

fn typed_value(kind: &str, text: &str) -> Value {
    match text {
        "null" | "<null>" => return Value::Null,
        "true" | "false" if kind == "BOOLEAN" || kind == "BIT" => return Value::boolean(text == "true"),
        _ => {}
    }
    if NUMBER_TYPES.contains(&kind) && is_number(text) {
        return Value::Bare(text.to_string());
    }
    let is_object = text.starts_with("java.util.GregorianCalendar[") || text.starts_with("[B@");
    if is_object || BINARY_TYPES.contains(&kind) {
        return Value::Missing;
    }
    Value::Text(java_date(text).unwrap_or_else(|| text.to_string()))
}

const MONTHS: &[&str] = &["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// `Thu May 24 17:00:30 CST 2018`, which databases do not read, is `2018-05-24 17:00:30`.
fn java_date(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split(' ').collect();
    let [_, month, day, time, _, year] = words[..] else {
        return None;
    };
    let month = MONTHS.iter().position(|name| *name == month)? + 1;
    let is_date = time.len() == 8 && time.contains(':') && year.parse::<u16>().is_ok() && day.parse::<u8>().is_ok();
    is_date.then(|| format!("{year}-{month:02}-{day} {time}"))
}
