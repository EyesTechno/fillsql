use super::{Reader, LONGEST_TEXT};
use crate::line::Line;
use crate::sql::looks_like_sql;
use crate::value::{Doubt, Statement, Value, Values};

/// The log of the server:
/// ```text
/// LOG:  execute <unnamed>: SELECT * FROM users WHERE id = $1
/// DETAIL:  parameters: $1 = '42'
/// LOG:  statement: SELECT * FROM users WHERE id = 42
/// ```
#[derive(Default)]
pub struct Postgres {
    /// The statements that wait for their values, with the process that runs each one.
    waiting: Vec<Executed>,
    is_in_statement: bool,
    /// Values that go on in the next line, because one of them has a line break.
    unfinished: Option<(String, String)>,
}

struct Executed {
    process: String,
    sql: String,
    /// A `statement:` has its values in it, and `execute` has them in another line.
    is_in_place: bool,
    doubt: Option<Doubt>,
}

const LOG: &str = "LOG:";
const DETAIL: &str = "DETAIL:";

impl Reader for Postgres {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        let can_go_on = |detail: &str| !line.has_time() && detail.len() < LONGEST_TEXT;
        if let Some((process, detail)) = self.unfinished.take().filter(|(_, detail)| can_go_on(detail)) {
            return self.read_values(process, format!("{detail}\n{}", without_tab(&line.text))).into_iter().collect();
        }
        if self.is_in_statement && !line.starts_entry() {
            if let Some(executed) = self.waiting.last_mut() {
                executed.sql.push('\n');
                executed.sql.push_str(without_tab(&line.text));
            }
            return Vec::new();
        }
        self.is_in_statement = false;
        if let Some(detail) = line.text.split_once(DETAIL).map(|(_, detail)| detail.trim_start()) {
            return self.read_values(process_of(line, DETAIL), detail.to_string()).into_iter().collect();
        }
        let Some((_, message)) = line.text.split_once(LOG) else {
            return Vec::new();
        };
        let process = process_of(line, LOG);
        let finished = self.take(&process);
        if let Some((action, sql)) = executed_sql(message) {
            let is_in_place = action == "statement";
            self.waiting.push(Executed { process, sql: sql.to_string(), is_in_place, doubt: None });
            self.is_in_statement = true;
        }
        finished.map(Executed::without_values).into_iter().collect()
    }

    fn finish(&mut self) -> Vec<Statement> {
        let waiting = self.waiting.drain(..).filter(|executed| looks_like_sql(&executed.sql));
        waiting.map(Executed::without_values).collect()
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

impl Executed {
    fn without_values(self) -> Statement {
        let statement =
            if self.is_in_place { Statement::in_place(&self.sql) } else { Statement::without_values(&self.sql) };
        statement.with_doubt(self.doubt)
    }
}

impl Postgres {
    fn read_values(&mut self, process: String, detail: String) -> Option<Statement> {
        let is_values = detail.get(..11).is_some_and(|start| start.eq_ignore_ascii_case("parameters:"));
        if !is_values {
            return None;
        }
        // A quote inside a value is doubled, so an odd number means that the last value has no end yet.
        if detail.matches('\'').count() % 2 == 1 {
            self.unfinished = Some((process, detail));
            return None;
        }
        // People paste the second line without its start. With only one statement there is no doubt.
        let is_cut = process.is_empty() && self.waiting.len() == 1;
        let executed = if is_cut { self.waiting.pop() } else { self.take(&process) }?;
        let values = Values::Ordered(read_values(&detail[11..]));
        Some(Statement::new(&executed.sql, values).with_doubt(executed.doubt))
    }

    fn take(&mut self, process: &str) -> Option<Executed> {
        let at = self.waiting.iter().position(|executed| executed.process == process)?;
        Some(self.waiting.remove(at)).filter(|executed| looks_like_sql(&executed.sql))
    }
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
