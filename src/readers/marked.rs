use super::{Reader, LONGEST_TEXT};
use crate::change::{goes_on_with, has_open_parenthesis, needs_more};
use crate::line::Line;
use crate::sql::{is_indented, is_piece_of_sql, looks_like_sql};
use crate::value::{Doubt, Statement};

/// How a log writes its statements: each one after a mark, in one line or in several.
pub struct Format {
    /// What follows the mark, which is not always a statement: `(0.1ms)  COMMIT`.
    pub after_mark: fn(&str) -> Option<&str>,
    /// The statement, if this has all of it and what the log writes after it. A batch has one for each row of values.
    pub whole: fn(&str) -> Vec<Statement>,
    /// The statement, when the log has another thing before anything that ends it.
    pub without_end: fn(&str) -> Statement,
    /// Does the log always write something after a statement? Then every line before it is part of the statement.
    pub has_end_mark: bool,
}

/// Reads the logs that have a [`Format`].
pub struct Marked {
    format: &'static Format,
    sql: Option<String>,
    doubt: Option<Doubt>,
}

impl Marked {
    pub fn new(format: &'static Format) -> Marked {
        Marked { format, sql: None, doubt: None }
    }

    /// Returns the statements if their end is here. If not, the next line can have more.
    fn go_on(&mut self, sql: String) -> Vec<Statement> {
        let statements = (self.format.whole)(&sql);
        if statements.is_empty() {
            self.sql = Some(sql);
            return Vec::new();
        }
        self.with_doubt(statements)
    }

    fn with_doubt(&mut self, statements: Vec<Statement>) -> Vec<Statement> {
        let doubt = self.doubt.take();
        let add = |statement: Statement| {
            let doubt = doubt.or(statement.doubt);
            statement.with_doubt(doubt)
        };
        statements.into_iter().map(add).collect()
    }

    fn is_next_line(&self, sql: &str, line: &Line) -> bool {
        let is_expected = self.format.has_end_mark && !line.text.trim().is_empty();
        let is_inside = is_indented(&line.text) && has_open_parenthesis(sql);
        let has_place = is_inside || is_below(sql, &line.text) || needs_more(sql);
        !line.starts_entry() && (is_expected || is_piece_of_sql(&line.text) || has_place)
    }
}

/// Some programs write the whole statement below the mark, with more spaces before it than other lines have.
fn is_below(sql: &str, line: &str) -> bool {
    let first_line = sql.strip_prefix('\n').and_then(|sql| sql.lines().next()).unwrap_or_default();
    let indent = |text: &str| text.len() - text.trim_start().len();
    indent(first_line) > 0 && indent(line) >= indent(first_line) && !line.trim().is_empty()
}

impl Reader for Marked {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        if let Some(sql) = (self.format.after_mark)(&line.text) {
            let mut statements = self.finish();
            if sql.trim().is_empty() {
                self.sql = Some(String::new());
            } else if looks_like_sql(sql) {
                statements.extend(self.go_on(sql.to_string()));
            }
            return statements;
        }
        match self.sql.take() {
            // Some programs leave an empty line before the statement.
            Some(sql) if sql.is_empty() && line.text.trim().is_empty() => {
                self.sql = Some(sql);
                Vec::new()
            }
            Some(sql) if self.is_next_line(&sql, line) => {
                if sql.len() < LONGEST_TEXT {
                    let is_strange = !goes_on_with(&sql, &line.text);
                    let statements = self.go_on(format!("{sql}\n{}", line.text));
                    if is_strange {
                        self.doubt(Doubt::Interrupted);
                    }
                    return statements;
                }
                self.sql = Some(sql);
                self.doubt(Doubt::Interrupted);
                self.finish()
            }
            sql => {
                self.sql = sql;
                self.finish()
            }
        }
    }

    fn finish(&mut self) -> Vec<Statement> {
        let sql = self.sql.take().filter(|sql| looks_like_sql(sql));
        let statement = sql.map(|sql| (self.format.without_end)(&sql));
        self.with_doubt(statement.into_iter().collect())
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
