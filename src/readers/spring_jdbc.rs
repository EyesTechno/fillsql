use super::bound::{java_date, open_statement, Binding, Open, Source};
use super::{Reader, LONGEST_TEXT};
use crate::line::Line;
use crate::sql::{looks_like_sql, quoted_length};
use crate::value::{is_number, Doubt, Statement, Value};

/// The statement is between brackets, and its values are in the lines after it:
/// ```text
/// DEBUG [main] o.s.jdbc.core.JdbcTemplate : Executing prepared SQL statement [SELECT * FROM users WHERE id = ?]
/// TRACE [main] o.s.jdbc.core.StatementCreatorUtils : Setting SQL statement parameter value: column index 1, parameter
///     value [42], value class [java.lang.Integer], SQL type unknown
/// ```
#[derive(Default)]
pub struct SpringJdbc {
    open: Vec<Open>,
    /// The end of the newest statement is in another line.
    is_in_statement: bool,
    /// A value with a line break, which goes on in the next line.
    unfinished: Option<(String, String)>,
}

const STATEMENTS: &[&str] = &[
    "Executing prepared SQL statement [",
    "Executing SQL statement [",
    "Executing SQL query [",
    "Executing SQL update [",
    "Executing SQL batch update [",
];
const BINDING: &str = "Setting SQL statement parameter value: column index ";
const VALUE_START: &str = ", parameter value [";
const CLASS_START: &str = "], value class [";
const TYPE_START: &str = "], SQL type ";

const NUMBER_CLASSES: &[&str] = &[
    "java.lang.Integer",
    "java.lang.Long",
    "java.lang.Short",
    "java.lang.Byte",
    "java.lang.Double",
    "java.lang.Float",
    "java.math.BigDecimal",
    "java.math.BigInteger",
];
/// What these print is the value.
const TEXT_CLASSES: &[&str] = &[
    "java.lang.String",
    "java.lang.Character",
    "java.util.UUID",
    "java.util.Date",
    "java.sql.Date",
    "java.sql.Time",
    "java.sql.Timestamp",
    "org.postgresql.util.PGobject",
];
const TIME_CLASSES: &str = "java.time.";
/// `Types.VARCHAR`: Spring sends the value as the text that is in the log, whatever its class is.
const VARCHAR: &str = "12";

impl Reader for SpringJdbc {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        let can_go_on = |text: &str| !line.has_time() && text.len() < LONGEST_TEXT;
        if let Some((thread, text)) = self.unfinished.take().filter(|(_, text)| can_go_on(text)) {
            return self.bind(thread, format!("{text}\n{}", line.text)).into_iter().collect();
        }
        if let Some((_, binding)) = line.text.split_once(BINDING) {
            return self.bind(line.thread_before(BINDING), binding.to_string()).into_iter().collect();
        }
        let start = STATEMENTS.iter().find_map(|mark| Some((mark, line.text.split_once(mark)?.1)));
        if let Some((mark, sql)) = start.filter(|(_, sql)| sql.trim().is_empty() || looks_like_sql(sql)) {
            let mut finished = self.interrupt();
            let before = open_statement(&mut self.open, line.thread_before(mark), Source::Logger, "");
            finished.extend(before.map(with_end));
            self.is_in_statement = true;
            finished.extend(self.go_on(sql));
            return finished;
        }
        if !self.is_in_statement {
            return Vec::new();
        }
        if line.has_time() || self.open.last().is_some_and(|open| open.sql.len() >= LONGEST_TEXT) {
            return self.interrupt();
        }
        self.go_on(&line.text).into_iter().collect()
    }

    fn finish(&mut self) -> Vec<Statement> {
        let interrupted = self.interrupt();
        let whole = self.open.drain(..).filter_map(Open::finished).map(with_end);
        interrupted.into_iter().chain(whole).collect()
    }

    fn is_in_statement(&self) -> bool {
        self.is_in_statement
    }

    fn doubt(&mut self, doubt: Doubt) {
        // The bracket at the end says that the others are whole.
        if let Some(newest) = self.open.last_mut().filter(|_| self.is_in_statement) {
            newest.doubt.get_or_insert(doubt);
        }
    }
}

impl SpringJdbc {
    /// Adds a line to the newest statement, which is returned if it ends here and needs no values.
    fn go_on(&mut self, text: &str) -> Option<Statement> {
        let newest = self.open.last_mut()?;
        newest.add_line(text);
        let end = end_of_brackets(&newest.sql)?;
        newest.sql.truncate(end);
        self.is_in_statement = false;
        if newest.places() > 0 {
            return None;
        }
        self.open.pop().and_then(Open::finished).map(with_end)
    }

    /// The log has another thing before the end of the newest statement.
    fn interrupt(&mut self) -> Vec<Statement> {
        if !std::mem::take(&mut self.is_in_statement) {
            return Vec::new();
        }
        let interrupted = self.open.pop().and_then(Open::finished);
        interrupted.map(|statement| statement.with_doubt(Some(Doubt::Interrupted))).into_iter().collect()
    }

    fn bind(&mut self, thread: String, text: String) -> Option<Statement> {
        if !text.contains(TYPE_START) {
            self.unfinished = Some((thread, text));
            return None;
        }
        let binding = read_binding(&text)?;
        // People paste the first line without its start. With only one statement there is no doubt.
        let is_cut = self.open.len() == 1 && self.open[0].thread.is_empty();
        self.open.iter_mut().find(|open| is_cut || open.thread == thread)?.bind(thread, binding)
    }
}

fn with_end(statement: Statement) -> Statement {
    Statement { is_end_known: true, ..statement }
}

/// Where the bracket that closes the statement is. The names of SQL Server and the arrays have brackets too.
fn end_of_brackets(sql: &str) -> Option<usize> {
    let mut depth = 0;
    let mut at = 0;
    while at < sql.len() {
        let rest = &sql[at..];
        if let Some(length) = quoted_length(rest) {
            at += length;
            continue;
        }
        let letter = rest.chars().next()?;
        match letter {
            '[' => depth += 1,
            ']' if depth == 0 => return Some(at),
            ']' => depth -= 1,
            _ => {}
        }
        at += letter.len_utf8();
    }
    None
}

/// `1, parameter value [42], value class [java.lang.Integer], SQL type unknown`
fn read_binding(text: &str) -> Option<Binding> {
    let (position, rest) = text.split_once(VALUE_START)?;
    let (rest, kind) = rest.rsplit_once(TYPE_START)?;
    let (value, class) = rest.rsplit_once(CLASS_START)?;
    let kind = kind.split_whitespace().next().unwrap_or_default();
    Some(Binding { position: position.parse::<usize>().ok()?.checked_sub(1)?, value: typed_value(value, class, kind) })
}

fn typed_value(text: &str, class: &str, kind: &str) -> Value {
    match (text, class) {
        ("null", "null") => return Value::Null,
        ("true" | "false", "java.lang.Boolean") => return Value::boolean(text == "true"),
        _ => {}
    }
    if NUMBER_CLASSES.contains(&class) && is_number(text) {
        return Value::Bare(text.to_string());
    }
    if TEXT_CLASSES.contains(&class) || class.starts_with(TIME_CLASSES) || kind == VARCHAR {
        return Value::Text(java_date(text).unwrap_or_else(|| text.to_string()));
    }
    Value::Missing
}
