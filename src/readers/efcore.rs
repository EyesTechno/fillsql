use super::Reader;
use crate::change::goes_on_with;
use crate::line::Line;
use crate::sql::{continues_after_gap, without_first_comments, word_length};
use crate::value::{is_number, Doubt, Statement, Value, Values};

/// The values come first, and the statement is in the lines after them:
/// ```text
/// Executed DbCommand (3ms) [Parameters=[@p0='42', @p1='a' (Size = 4000)], CommandType='Text', CommandTimeout='30']
/// SELECT * FROM [Users] WHERE [Id] = @p0
/// ```
#[derive(Default)]
pub struct EfCore {
    current: Option<Command>,
}

struct Command {
    parameters: Vec<Parameter>,
    sql: String,
    /// The console logger moves all the lines to the right.
    margin: Option<usize>,
    /// The last line was empty: the statement can end there, or have `-- a tag` before the empty line.
    has_gap: bool,
    doubt: Option<Doubt>,
}

/// `@p1='a' (Size = 4000) (DbType = String)`
struct Parameter {
    name: String,
    /// `None` is NULL. An array keeps its braces: `{ '5', '4' }`.
    text: Option<String>,
    details: String,
}

const COMMAND: &str = "DbCommand (";
const BEFORE_RUN: &str = "Executing DbCommand [";
/// Some formats of Serilog write the name of the logger at the end, after the statement.
const LOGGER: &str = "Microsoft.EntityFrameworkCore.Database.Command";
const VALUES_START: &str = "[Parameters=[";
const VALUES_END: &str = "], CommandType='";

/// How the other messages of Entity Framework start. Without the header of a logger, they look like part of the
/// statement before them.
const OTHER_MESSAGES: &[&str] = &[
    "Creating DbCommand for",
    "Created DbCommand for",
    "Initialized DbCommand for",
    "A data reader ",
    "Closing data reader ",
    "Opening connection to",
    "Opened connection to",
    "Closing connection to",
    "Closed connection to",
    "Beginning transaction",
    "Began transaction",
    "Committing transaction",
    "Committed transaction",
    "Rolling back transaction",
    "Rolled back transaction",
    "Disposing transaction",
    "Disposing connection to",
    "Disposed connection to",
    "Acquiring an exclusive lock ",
    "Applying migration '",
    "Reverting migration '",
    "An exception occurred ",
];

/// How a line of a migration can start, because Entity Framework sends several statements together. It writes them in
/// capitals, and a sentence does not.
const SCRIPT_WORDS: &[&str] = &["IF", "BEGIN", "GO", "PRAGMA", "PRINT", "DO", "LOCK", "COMMENT"];

/// Entity Framework writes `?` in place of the values, unless EnableSensitiveDataLogging is on.
const HIDDEN: &str = "?";

impl Reader for EfCore {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        if let Some(command) = read_command(&line.text) {
            let finished = self.finish();
            self.current = Some(command);
            return finished;
        }
        // The same statement comes again when it has run.
        if line.text.contains(BEFORE_RUN) {
            return self.finish();
        }
        let Some(command) = &mut self.current else {
            return Vec::new();
        };
        if line.starts_entry() || !command.goes_on_with(&line.text) {
            return self.finish();
        }
        command.add(&line.text);
        Vec::new()
    }

    fn finish(&mut self) -> Vec<Statement> {
        self.current.take().and_then(Command::statement).into_iter().collect()
    }

    fn is_in_statement(&self) -> bool {
        self.current.is_some()
    }

    fn doubt(&mut self, doubt: Doubt) {
        if let Some(command) = &mut self.current {
            command.doubt.get_or_insert(doubt);
        }
    }
}

impl Command {
    fn goes_on_with(&self, text: &str) -> bool {
        if text.trim().is_empty() {
            return true;
        }
        let has_margin = self.margin.is_some_and(|margin| margin > 0);
        let is_after_end = self.has_gap && !has_margin && !continues_after_gap(&self.sql, text);
        let is_left_of_margin = self.margin.is_some_and(|margin| margin_of(text) < margin);
        let is_other_message = OTHER_MESSAGES.iter().any(|start| text.trim_start().starts_with(start));
        !is_after_end && !is_left_of_margin && !is_other_message && !is_exception(text)
    }

    fn add(&mut self, text: &str) {
        self.has_gap = text.trim().is_empty();
        if !self.has_gap {
            let margin = *self.margin.get_or_insert(margin_of(text));
            let text = &text[margin..];
            if is_foreign(&self.sql, text) {
                self.doubt.get_or_insert(Doubt::Interrupted);
            }
            self.sql.push_str(text);
        }
        self.sql.push('\n');
    }

    fn statement(self) -> Option<Statement> {
        let sql = self.sql.trim();
        let sql = sql.strip_suffix(LOGGER).unwrap_or(sql).trim_end();
        let is_statement =
            without_first_comments(&self.sql).starts_with(|first: char| first.is_alphabetic() || "(/[".contains(first));
        let has_bit = has_numeric_booleans(&self.sql, &self.parameters);
        // Only SQL Server has names in brackets, and it writes bytes as `0x0102`.
        let is_sql_server = self.sql.contains('[');
        let values = self.parameters.iter().map(|parameter| {
            // `p0='1', @p0='2'`: the log does not say which one is `@p0` in the statement.
            let is_other = |other: &Parameter| other.name == parameter.name && other.text != parameter.text;
            let value = if self.parameters.iter().any(is_other) {
                Value::Missing
            } else {
                parameter.value(has_bit, is_sql_server)
            };
            (parameter.name.clone(), value)
        });
        // The values come before the statement, so they do not say that it is whole.
        is_statement.then(|| Statement {
            is_end_known: false,
            ..Statement::new(sql, Values::Named(values.collect())).with_doubt(self.doubt)
        })
    }
}

/// Is this line of another program that writes in the same log?
fn is_foreign(sql: &str, line: &str) -> bool {
    let is_script = SCRIPT_WORDS.contains(&&line[..word_length(line)]);
    !sql.is_empty() && !is_script && line != LOGGER && !goes_on_with(sql, line)
}

impl Parameter {
    fn value(&self, has_numeric_booleans: bool, is_sql_server: bool) -> Value {
        let is_text = self.details.contains("Size =");
        match self.text.as_deref() {
            None => Value::Null,
            Some(HIDDEN) => Value::Missing,
            Some(array) if array.starts_with("{ ") => Value::Missing,
            Some("True") if !is_text && has_numeric_booleans => Value::Bare("1".to_string()),
            Some("False") if !is_text && has_numeric_booleans => Value::Bare("0".to_string()),
            Some(text) if !is_text && is_number(text) => Value::Bare(text.to_string()),
            Some(text) => match text.strip_prefix("0x").map(|digits| (digits, bytes_of(digits))) {
                // A long value is cut: `0x89504E47...`
                Some((digits, None)) if digits.ends_with("...") => Value::Missing,
                Some((_, Some(_))) if is_sql_server => Value::Bare(text.to_string()),
                Some((_, Some(bytes))) => Value::Bytes(bytes),
                _ => Value::Text(text.to_string()),
            },
        }
    }
}

pub fn bytes_of(digits: &str) -> Option<Vec<u8>> {
    let is_bytes = digits.len() % 2 == 0 && digits.bytes().all(|digit| digit.is_ascii_hexdigit());
    is_bytes.then(|| {
        let pairs = (0..digits.len()).step_by(2);
        pairs.filter_map(|at| u8::from_str_radix(&digits[at..at + 2], 16).ok()).collect()
    })
}

/// SQL Server, SQLite and MySQL store 1 and 0. Only the driver of PostgreSQL never writes a `Size`.
fn has_numeric_booleans(sql: &str, parameters: &[Parameter]) -> bool {
    sql.contains(['[', '`']) || parameters.iter().any(|parameter| parameter.details.contains("Size ="))
}

/// `Microsoft.Data.SqlClient.SqlException (0x80131904): ...` follows a statement that failed.
fn is_exception(text: &str) -> bool {
    if text.starts_with("Unhandled exception") {
        return true;
    }
    let first_word = text.split_whitespace().next().unwrap_or_default();
    first_word.contains('.') && first_word.trim_end_matches(':').ends_with("Exception")
}

fn read_command(text: &str) -> Option<Command> {
    let (_, after) = text.split_once(COMMAND)?;
    let (_, after) = after.split_once(VALUES_START)?;
    let (parameters, after) = after.rsplit_once(VALUES_END).or_else(|| after.split_once(']'))?;
    let is_procedure = after.starts_with("StoredProcedure");
    let mut command = Command {
        parameters: read_parameters(parameters),
        sql: String::new(),
        margin: Some(margin_of(text)).filter(|margin| *margin > 0),
        has_gap: false,
        doubt: None,
    };
    let sql = after.split_once(']').map_or("", |(_, sql)| sql).trim();
    if !sql.is_empty() {
        command.sql = format!("{sql}\n");
    }
    (!is_procedure).then_some(command)
}

/// Quotes inside a value are not doubled, so a value ends only where another parameter follows.
fn read_parameters(text: &str) -> Vec<Parameter> {
    let mut parameters = Vec::new();
    let mut start = 0;
    for (at, separator) in text.match_indices(", ") {
        let next = at + separator.len();
        if ends_parameter(&text[start..at]) && starts_parameter(&text[next..]) {
            parameters.extend(read_parameter(&text[start..at]));
            start = next;
        }
    }
    parameters.extend(read_parameter(&text[start..]));
    parameters
}

fn ends_parameter(text: &str) -> bool {
    text.ends_with(['\'', ')', '}']) || text.ends_with("=NULL")
}

/// `@name='`, `name='`, `@name=NULL` or, for an array, `@name={`
fn starts_parameter(text: &str) -> bool {
    let Some((name, value)) = text.strip_prefix('@').unwrap_or(text).split_once('=') else {
        return false;
    };
    let is_name = !name.is_empty() && name.chars().all(|letter| letter.is_alphanumeric() || letter == '_');
    is_name && (value.starts_with(['\'', '{']) || value.starts_with("NULL"))
}

fn read_parameter(text: &str) -> Option<Parameter> {
    let (name, value) = text.strip_prefix('@').unwrap_or(text).split_once('=')?;
    let (value, details) = match value.strip_prefix('\'') {
        Some(quoted) => quoted.rsplit_once('\'').map(|(value, details)| (Some(value.to_string()), details))?,
        None if value.starts_with('{') => (Some(value.to_string()), ""),
        None => (None, value),
    };
    Some(Parameter { name: name.to_string(), text: value, details: details.to_string() })
}

fn margin_of(text: &str) -> usize {
    text.len() - text.trim_start_matches(' ').len()
}
