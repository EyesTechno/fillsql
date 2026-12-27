use super::{Reader, LONGEST_TEXT};
use crate::change::needs_more;
use crate::line::Line;
use crate::sql::{continues_sql, is_indented, looks_like_sql};
use crate::value::{Doubt, Statement, Value, Values};

/// The log of the server:
/// ```text
/// LOG:  execute <unnamed>: SELECT * FROM users WHERE id = $1
/// DETAIL:  parameters: $1 = '42'
/// LOG:  statement: SELECT * FROM users WHERE id = 42
/// ERROR:  division by zero
/// CONTEXT:  unnamed portal with parameters: $1 = '0'
/// STATEMENT:  SELECT 1 / $1
/// LOG:  duration: 3.651 ms  plan:
///     Query Text: SELECT * FROM users WHERE id = $1
///     Query Parameters: $1 = '42'
///     Seq Scan on users  (cost=0.00..1.01 rows=1 width=36)
/// ```
#[derive(Default)]
pub struct Postgres {
    /// The statements that wait for their values, with the process that runs each one.
    waiting: Vec<Executed>,
    is_in_statement: bool,
    /// Values that go on in the next line, because one of them has a line break.
    unfinished: Option<Parameters>,
    /// The values of a statement that failed, which come before it.
    failed: Option<Parameters>,
    /// The process whose plan is in the next lines.
    planner: Option<String>,
    /// The last statement of each process, to know its copy.
    last: Vec<(String, String, Source)>,
}

struct Executed {
    process: String,
    sql: String,
    source: Source,
    /// A `statement:` has its values in it, and `execute` has them in another line.
    is_in_place: bool,
    /// The server writes a tab before each line after the first one, but a log that somebody pasted can lose them.
    has_tabs: bool,
    /// The values that came before the statement.
    values: Option<Vec<Value>>,
    doubt: Option<Doubt>,
    /// The one before it, which needs values. If this is the same statement, this is the one that can have them.
    before: Option<Box<Executed>>,
}

/// The server can write the same statement when it starts, when it fails and with its plan.
#[derive(Clone, Copy, PartialEq)]
enum Source {
    Log,
    Error,
    Plan,
}

struct Parameters {
    process: String,
    mark: &'static str,
    text: String,
}

const LOG: &str = "LOG:";
const DETAIL: &str = "DETAIL:";
const CONTEXT: &str = "CONTEXT:";
const STATEMENT: &str = "STATEMENT:  ";
const MARKS: &[&str] = &[LOG, DETAIL, CONTEXT, STATEMENT];

const PLAN: &str = "plan:";
const PLAN_STATEMENT: &str = "Query Text: ";
const PLAN_PARAMETERS: &str = "Query Parameters: ";
/// Every plan has it in its first line.
const PLAN_COST: &str = "  (cost=";

/// What is before the values, in any of the marks and in capitals or not.
const PARAMETERS: &str = "parameters: ";
/// More processes than these do not write at the same time.
const MOST_PROCESSES: usize = 200;

impl Reader for Postgres {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        let can_go_on = |parameters: &Parameters| !line.has_time() && parameters.text.len() < LONGEST_TEXT;
        if let Some(mut parameters) = self.unfinished.take().filter(can_go_on) {
            parameters.text = format!("{}\n{}", parameters.text, without_tab(&line.text));
            return self.read_values(parameters);
        }
        if self.is_in_statement && !line.starts_entry() {
            if self.waiting.last().is_some_and(|newest| newest.goes_on_with(&line.text)) {
                return self.go_on(&line.text);
            }
            self.end_lines();
            return Vec::new();
        }
        self.is_in_statement = false;
        if let Some(sql) = line.text.trim_start().strip_prefix(PLAN_STATEMENT) {
            let process = self.planner.take().unwrap_or_default();
            return self.start(process, sql, Source::Plan);
        }
        let first_mark = MARKS.iter().filter_map(|mark| Some((line.text.find(mark)?, *mark))).min();
        let Some((at, mark)) = first_mark else {
            return Vec::new();
        };
        let process = process_of(line, mark);
        let message = line.text[at + mark.len()..].trim_start();
        match mark {
            LOG => self.read_message(process, message),
            STATEMENT => self.start(process, message, Source::Error),
            _ => self.read_values(Parameters { process, mark, text: message.to_string() }),
        }
    }

    fn finish(&mut self) -> Vec<Statement> {
        let waiting = std::mem::take(&mut self.waiting);
        waiting.into_iter().flat_map(|executed| self.end(executed)).collect()
    }

    fn is_in_statement(&self) -> bool {
        self.is_in_statement
    }

    fn doubt(&mut self, doubt: Doubt) {
        for executed in &mut self.waiting {
            executed.doubt.get_or_insert(doubt);
        }
    }
}

impl Postgres {
    fn read_message(&mut self, process: String, message: &str) -> Vec<Statement> {
        if message.starts_with("duration:") && message.trim_end().ends_with(PLAN) {
            self.planner = Some(process.clone());
        }
        let Some((action, sql)) = executed_sql(message) else {
            return self.take(&process).map(|executed| self.end(executed)).unwrap_or_default();
        };
        let finished = self.start(process, sql, Source::Log);
        if let Some(newest) = self.waiting.last_mut() {
            newest.is_in_place = action == "statement";
        }
        finished
    }

    /// The statement of this process before this one will not get more values.
    fn start(&mut self, process: String, sql: &str, source: Source) -> Vec<Statement> {
        let mut before = self.take(&process);
        let mut finished = Vec::new();
        if let Some(executed) = before.take_if(|before| before.source == Source::Log || before.values.is_some()) {
            finished = self.end(executed);
        } else if let Some(executed) = &mut before {
            finished = self.end_before(executed);
        }
        let failed = self.failed.take_if(|failed| source == Source::Error && failed.process == process);
        self.waiting.push(Executed {
            process,
            sql: sql.to_string(),
            source,
            is_in_place: false,
            has_tabs: false,
            values: failed.and_then(|failed| failed.values()),
            doubt: None,
            before: before.map(Box::new),
        });
        self.is_in_statement = true;
        finished
    }

    /// This line is of another program, or part of the statement without its tab. A tab before says which one.
    fn end_lines(&mut self) {
        self.is_in_statement = false;
        if let Some(newest) = self.waiting.last_mut().filter(|newest| !newest.has_tabs) {
            newest.doubt.get_or_insert(Doubt::Interrupted);
        }
    }

    fn go_on(&mut self, line: &str) -> Vec<Statement> {
        let text = without_tab(line);
        let Some(newest) = self.waiting.last_mut() else {
            return Vec::new();
        };
        if newest.source == Source::Plan {
            if let Some(values) = text.trim_start().strip_prefix(PLAN_PARAMETERS) {
                self.is_in_statement = false;
                let process = newest.process.clone();
                return self.read_values(Parameters { process, mark: DETAIL, text: format!("{PARAMETERS}{values}") });
            }
            if text.contains(PLAN_COST) {
                self.is_in_statement = false;
                return Vec::new();
            }
        }
        newest.has_tabs |= line.starts_with('\t');
        newest.sql.push('\n');
        newest.sql.push_str(text);
        Vec::new()
    }

    fn read_values(&mut self, parameters: Parameters) -> Vec<Statement> {
        let Some(values) = parameters.values() else {
            return Vec::new();
        };
        // A quote inside a value is doubled, so an odd number means that the last value has no end yet.
        if parameters.text.matches('\'').count() % 2 == 1 {
            self.unfinished = Some(parameters);
            return Vec::new();
        }
        if parameters.mark == CONTEXT {
            self.failed = Some(parameters);
            return Vec::new();
        }
        // People paste the second line without its start. With only one statement there is no doubt.
        let is_cut = parameters.process.is_empty() && self.waiting.len() == 1;
        let executed = if is_cut { self.waiting.pop() } else { self.take(&parameters.process) };
        executed.map(|executed| self.end(Executed { values: Some(values), ..executed })).unwrap_or_default()
    }

    fn take(&mut self, process: &str) -> Option<Executed> {
        let at = self.waiting.iter().position(|executed| executed.process == process)?;
        Some(self.waiting.remove(at))
    }

    fn end(&mut self, mut executed: Executed) -> Vec<Statement> {
        let mut statements = self.end_before(&mut executed);
        if looks_like_sql(&executed.sql) && !self.is_copy(&executed) {
            statements.push(executed.statement());
        }
        statements
    }

    fn end_before(&mut self, executed: &mut Executed) -> Vec<Statement> {
        let before = executed.before.take().filter(|before| before.sql.trim() != executed.sql.trim());
        before.map(|before| self.end(*before)).unwrap_or_default()
    }

    /// Has the log written this statement already, in another way?
    fn is_copy(&mut self, executed: &Executed) -> bool {
        let sql = executed.sql.trim().to_string();
        let before = self.last.iter().position(|(process, ..)| *process == executed.process);
        let last = before.map(|at| self.last.remove(at));
        if last.is_some_and(|(_, last, source)| last == sql && source != executed.source) {
            return true;
        }
        if self.last.len() == MOST_PROCESSES {
            self.last.remove(0);
        }
        self.last.push((executed.process.clone(), sql, executed.source));
        false
    }
}

impl Executed {
    fn goes_on_with(&self, line: &str) -> bool {
        let is_sure = line.starts_with('\t') || line.trim().is_empty() || self.source == Source::Plan;
        let is_sql = continues_sql(line) || needs_more(&self.sql);
        is_sure || (is_sql && (is_indented(line) || !self.has_tabs))
    }

    fn statement(self) -> Statement {
        let sql = &self.sql;
        let statement = match self.values {
            Some(values) => {
                let doubt = values.iter().any(is_dotted).then_some(Doubt::DottedValue);
                Statement::new(sql, Values::Ordered(values)).with_doubt(doubt)
            }
            None if self.is_in_place || !sql.contains("$1") => Statement::in_place(sql),
            None => Statement::without_values(sql),
        };
        let doubt = self.doubt.or(statement.doubt);
        // The values of an error come before the statement, so they do not say that it is whole.
        let is_end_known = statement.is_end_known && self.source != Source::Error;
        Statement { doubt, is_end_known, ..statement }
    }
}

impl Parameters {
    /// The values in `parameters: $1 = '42'` or `unnamed portal with parameters: $1 = '42'`.
    fn values(&self) -> Option<Vec<Value>> {
        let first_value = self.text.find("$1 = ")?;
        let is_list = self.text[..first_value].to_ascii_lowercase().ends_with(PARAMETERS);
        is_list.then(|| read_values(&self.text[first_value..]))
    }
}

fn is_dotted(value: &Value) -> bool {
    matches!(value, Value::Text(text) if text.ends_with("..."))
}

/// `[205]:[21]`, `[44447()-847] [SELECT]` and `postgres[792]: [21-1]`: only the first number is the process.
fn process_of(line: &Line, mark: &str) -> String {
    let header = line.text.split(mark).next().unwrap_or_default();
    let number = header.split('[').skip(1).find_map(|group| {
        let end = group.find(|letter: char| !letter.is_ascii_digit())?;
        (end > 0 && group[end..].starts_with([']', '('])).then(|| group[..end].to_string())
    });
    number.unwrap_or_else(|| line.thread_before(mark))
}

/// The server writes a tab before each line that goes on with an entry.
fn without_tab(text: &str) -> &str {
    text.strip_prefix('\t').unwrap_or(text)
}

/// The two parts of `execute S_1/C_2: SELECT ...` or `statement: SELECT ...`. Before them there can be
/// `duration: 0.030 ms`. The same statement also has a `parse` and a `bind`.
fn executed_sql(message: &str) -> Option<(&str, &str)> {
    let message = message.trim_start();
    let message = match message.strip_prefix("duration:") {
        Some(duration) => duration.split_once(" ms ")?.1.trim_start(),
        None => message,
    };
    let (action, sql) = message.split_once(':')?;
    let sql = sql.trim_start();
    let is_executed = action == "statement" || action.starts_with("execute ");
    // The statement can start in the next line.
    (is_executed && (sql.is_empty() || looks_like_sql(sql))).then_some((action, sql))
}

/// `$1 = 'it''s', $2 = NULL`
fn read_values(text: &str) -> Vec<Value> {
    let mut values = Vec::new();
    let mut rest = text;
    while let Some((_, after)) = rest.split_once(" = ") {
        let Some(quoted) = after.strip_prefix('\'') else {
            values.push(Value::Null);
            rest = after;
            continue;
        };
        let (value, after) = read_quoted(quoted);
        values.push(Value::Text(value));
        rest = after;
    }
    values
}

/// Up to a quote that is not doubled.
fn read_quoted(text: &str) -> (String, &str) {
    let mut value = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('\'') {
        value.push_str(before);
        match after.strip_prefix('\'') {
            Some(after) => {
                value.push('\'');
                rest = after;
            }
            None => return (value, after),
        }
    }
    value.push_str(rest);
    (value, "")
}
