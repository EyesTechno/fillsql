use super::Reader;
use crate::line::Line;
use crate::sql::looks_like_sql;
use crate::value::{Statement, Value, Values};

/// The log of the server:
/// ```text
/// LOG:  execute <unnamed>: SELECT * FROM users WHERE id = $1
/// DETAIL:  parameters: $1 = '42'
/// ```
#[derive(Default)]
pub struct Postgres {
    /// The statements that wait for their values, with the process that runs each one.
    waiting: Vec<(String, String)>,
    is_in_statement: bool,
    /// Values that go on in the next line, because one of them has a line break.
    unfinished: Option<(String, String)>,
}

const LOG: &str = "LOG:";
const DETAIL: &str = "DETAIL:";

impl Reader for Postgres {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        if let Some((process, detail)) = self.unfinished.take().filter(|_| !line.has_time()) {
            return self.read_values(process, format!("{detail}\n{}", without_tab(&line.text))).into_iter().collect();
        }
        if self.is_in_statement && !line.starts_entry() {
            if let Some((_, sql)) = self.waiting.last_mut() {
                sql.push('\n');
                sql.push_str(without_tab(&line.text));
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
        if let Some(sql) = executed_sql(message) {
            self.waiting.push((process, sql.to_string()));
            self.is_in_statement = true;
        }
        finished.map(|sql| Statement::without_values(&sql)).into_iter().collect()
    }

    fn finish(&mut self) -> Vec<Statement> {
        let waiting = self.waiting.drain(..).filter(|(_, sql)| looks_like_sql(sql));
        waiting.map(|(_, sql)| Statement::without_values(&sql)).collect()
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
        let sql = if is_cut { self.waiting.pop().map(|(_, sql)| sql) } else { self.take(&process) }?;
        Some(Statement::new(&sql, Values::Ordered(read_values(&detail[11..]))))
    }

    fn take(&mut self, process: &str) -> Option<String> {
        let at = self.waiting.iter().position(|(waiting, _)| waiting == process)?;
        Some(self.waiting.remove(at).1).filter(|sql| looks_like_sql(sql))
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

/// `duration: 0.030 ms  execute S_1/C_2: SELECT ...`. The same statement also has a `parse` and a `bind`.
fn executed_sql(message: &str) -> Option<&str> {
    let (before, after) = message.split_once("execute ")?;
    let is_start = before.trim().is_empty() || before.trim_start().starts_with("duration:");
    let (_, sql) = after.split_once(':')?;
    let sql = sql.trim_start();
    // The statement can start in the next line.
    (is_start && (sql.is_empty() || looks_like_sql(sql))).then_some(sql)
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
