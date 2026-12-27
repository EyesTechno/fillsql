use super::marked::{Format, Marked};
use super::Reader;
use crate::line::Line;
use crate::sql::{count_places, has_same_text, split};
use crate::value::{Doubt, Statement, Values};

/// jOOQ writes each statement twice, the second time with its values, unless it has none:
/// ```text
/// LoggerListener : Executing query          : select * from users where id = ?
/// LoggerListener : -> with bind values      : select * from users where id = 42
/// ```
pub struct Jooq {
    with_places: Marked,
    with_values: Marked,
    /// The statements that wait for the same one with values. With several threads, there can be more than one.
    waiting: Vec<Statement>,
}

const WITH_PLACES: Format = Format {
    after_mark: |text| after(text, "Executing query  ").or_else(|| after(text, "Executing batch query  ")),
    whole: |_| Vec::new(),
    without_end: Statement::without_values,
    has_end_mark: false,
};

const WITH_VALUES: Format = Format {
    after_mark: |text| after(text, "-> with bind values  "),
    whole: |_| Vec::new(),
    without_end: statement_with_values,
    has_end_mark: false,
};

/// What jOOQ writes after a statement that has long values, unless its level is TRACE.
const CUT_VALUES_NOTE: &str = " -- Bind values may have been abbreviated";

impl Default for Jooq {
    fn default() -> Jooq {
        Jooq { with_places: Marked::new(&WITH_PLACES), with_values: Marked::new(&WITH_VALUES), waiting: Vec::new() }
    }
}

impl Reader for Jooq {
    fn read(&mut self, line: &Line) -> Vec<Statement> {
        let with_places = self.with_places.read(line);
        let with_values = self.with_values.read(line);
        self.pair(with_places, with_values)
    }

    fn finish(&mut self) -> Vec<Statement> {
        let with_places = self.with_places.finish();
        let with_values = self.with_values.finish();
        let mut statements = self.pair(with_places, with_values);
        statements.append(&mut self.waiting);
        statements
    }

    fn is_in_statement(&self) -> bool {
        self.with_places.is_in_statement() || self.with_values.is_in_statement()
    }

    fn doubt(&mut self, doubt: Doubt) {
        self.with_places.doubt(doubt);
        self.with_values.doubt(doubt);
    }
}

impl Jooq {
    fn pair(&mut self, with_places: Vec<Statement>, with_values: Vec<Statement>) -> Vec<Statement> {
        let (waiting, mut ready): (Vec<_>, Vec<_>) = with_places.into_iter().partition(has_places);
        self.waiting.extend(waiting);
        for statement in with_values {
            let same = self.waiting.iter().rposition(|waiting| has_same_text(&waiting.sql, &statement.sql));
            // jOOQ can write `timestamp '2024-01-02'` where the other one has `cast(? as timestamp)`.
            let same = same.or(self.waiting.len().checked_sub(1));
            if let Some(at) = same {
                self.waiting.remove(at);
            }
            ready.push(statement);
        }
        ready
    }
}

fn has_places(statement: &Statement) -> bool {
    count_places(&split(&statement.sql, &Values::Ordered(Vec::new()))) > 0
}

fn after<'a>(text: &'a str, mark: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(mark)?;
    rest.trim_start().strip_prefix(':').map(str::trim_start)
}

fn statement_with_values(sql: &str) -> Statement {
    match sql.split_once(CUT_VALUES_NOTE) {
        Some((sql, _)) => Statement::in_place(sql).with_doubt(Some(Doubt::CutValues)),
        None => Statement::in_place(sql),
    }
}
