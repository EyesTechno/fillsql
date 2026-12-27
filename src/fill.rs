use std::borrow::Cow;

use crate::sql::{self, Piece};
use crate::value::{Statement, Value, Values};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dialect {
    MySql,
    Unknown,
}

const NOTE: &str = "-- fillsql: ";

/// The statement with its values in place, ready to run, and before it a comment if something is not sure.
pub fn fill(statement: &Statement, dialect: Dialect) -> String {
    let dialect = if statement.sql.contains('`') { Dialect::MySql } else { dialect };
    let pieces = sql::split(&statement.sql, &statement.values);
    let mut notes = Vec::new();
    if statement.is_interrupted {
        notes.push("is the statement complete? The log has other lines in the middle of it".to_string());
    }
    let filled = match count_problem(&pieces, &statement.values) {
        Some(problem) => {
            notes.push(problem);
            statement.sql.clone()
        }
        None => {
            notes.extend(spare_values(&pieces, &statement.values));
            let mut filler = Filler::new(statement, dialect);
            filler.write(&pieces);
            notes.extend(filler.notes());
            filler.output
        }
    };
    let notes: String = notes.iter().map(|note| format!("{NOTE}{note}\n")).collect();
    notes + &terminated(&filled)
}

/// With one value more or less than places, any of them could be in the wrong place.
fn count_problem(pieces: &[Piece], values: &Values) -> Option<String> {
    let Values::Ordered(values) = values else {
        return None;
    };
    let places = sql::count_places(pieces);
    // `$1` says which value it needs, so the others stay in their place without the spare ones.
    let has_spare_values = sql::has_numbers(pieces) && places < values.len();
    if places == values.len() || has_spare_values {
        return None;
    }
    if values.is_empty() {
        return Some(format!("the log has no values for this statement, which needs {places}"));
    }
    Some(format!("not filled, because it has {places} places and the log has {} values", values.len()))
}

/// A value without a place can mean that the log lost the end of the statement, and with it a `WHERE`.
fn spare_values(pieces: &[Piece], values: &Values) -> Option<String> {
    let spare = match values {
        Values::Ordered(values) => values.len().saturating_sub(sql::count_places(pieces)),
        Values::Named(values) => {
            let has_place =
                |name: &str| pieces.iter().any(|piece| matches!(piece, Piece::Name(place) if *place == name));
            // Entity Framework logs a null, and then writes `IS NULL` in the statement.
            values.iter().filter(|(name, value)| *value != Value::Null && !has_place(name)).count()
        }
    };
    (spare > 0).then(|| format!("is the statement complete? It does not use {spare} of the values in the log"))
}

fn terminated(sql: &str) -> String {
    let sql = sql.trim_end();
    if sql.ends_with(';') {
        return format!("{sql}\n");
    }
    let last_line = sql.lines().last().unwrap_or_default();
    // A comment in the last line would hide the semicolon.
    let before = if last_line.contains("--") { "\n" } else { "" };
    format!("{sql}{before};\n")
}

struct Filler<'a> {
    statement: &'a Statement,
    dialect: Dialect,
    /// Only PostgreSQL has `$1`.
    is_postgres: bool,
    output: String,
    missing: usize,
    has_backslash: bool,
}

impl<'a> Filler<'a> {
    fn new(statement: &'a Statement, dialect: Dialect) -> Self {
        let is_postgres = dialect != Dialect::MySql && statement.sql.contains("$1");
        Filler { statement, dialect, is_postgres, output: String::new(), missing: 0, has_backslash: false }
    }

    fn write(&mut self, pieces: &[Piece]) {
        for piece in pieces {
            let value = match piece {
                Piece::Text(text) => {
                    self.output.push_str(text);
                    continue;
                }
                Piece::Position(position) | Piece::Number(position) => self.ordered(*position),
                Piece::Name(name) => self.named(name),
            };
            self.write_value(&value, piece);
        }
    }

    fn ordered(&self, position: usize) -> Value {
        match &self.statement.values {
            Values::Ordered(values) => values.get(position).cloned().unwrap_or(Value::Missing),
            Values::Named(_) => Value::Missing,
        }
    }

    fn named(&self, name: &str) -> Value {
        match &self.statement.values {
            Values::Named(values) => values.iter().find(|(known, _)| known == name).map(|(_, value)| value.clone()),
            Values::Ordered(_) => None,
        }
        .unwrap_or(Value::Missing)
    }

    fn write_value(&mut self, value: &Value, piece: &Piece) {
        let literal = match value {
            Value::Missing => {
                self.missing += 1;
                place_name(piece)
            }
            value => self.literal(value),
        };
        // `a -?` with -1 would become `a --1`, a comment, and `limit?` would become `limit5`.
        let joins_minus = self.output.ends_with('-') && literal.starts_with('-');
        let joins_word = self.output.ends_with(|letter: char| letter.is_alphanumeric());
        if joins_minus || joins_word {
            self.output.push(' ');
        }
        self.output.push_str(&literal);
    }

    fn literal(&mut self, value: &Value) -> String {
        match value {
            Value::Null => "NULL".to_string(),
            Value::Bare(text) => text.clone(),
            Value::Text(text) => self.quoted(text),
            Value::Bytes(bytes) if self.is_postgres => format!("'\\x{}'", hexadecimal(bytes)),
            Value::Bytes(bytes) => format!("X'{}'", hexadecimal(bytes)),
            Value::List(values) if self.is_postgres => format!("'{}'", array(values).replace('\'', "''")),
            Value::List(values) => self.joined(values),
            Value::Tuple(values) => format!("({})", self.joined(values)),
            Value::Missing => "?".to_string(),
        }
    }

    fn joined(&mut self, values: &[Value]) -> String {
        let literals: Vec<String> = values.iter().map(|value| self.literal(value)).collect();
        literals.join(", ")
    }

    fn quoted(&mut self, text: &str) -> String {
        let mut text = Cow::Borrowed(text);
        if text.contains('\\') {
            match self.dialect {
                Dialect::MySql => text = Cow::Owned(text.replace('\\', "\\\\")),
                // In MySQL, names do not go between double quotes.
                Dialect::Unknown => self.has_backslash = !self.is_postgres && !self.statement.sql.contains('"'),
            }
        }
        format!("'{}'", text.replace('\'', "''"))
    }

    fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if self.missing > 0 {
            notes.push(format!("the log does not show {} of the values", self.missing));
        }
        if self.has_backslash {
            notes.push("a text has \\ in it: for MySQL, use --mysql".to_string());
        }
        notes
    }
}

fn place_name(piece: &Piece) -> String {
    match piece {
        Piece::Name(name) => format!("@{name}"),
        _ => "?".to_string(),
    }
}

fn hexadecimal(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// How PostgreSQL writes an array as a text: `{1,"a b",NULL}`.
fn array(values: &[Value]) -> String {
    let elements: Vec<String> = values
        .iter()
        .map(|value| match value {
            Value::Null | Value::Missing => "NULL".to_string(),
            Value::Bare(text) => text.clone(),
            Value::Text(text) => format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"")),
            Value::Bytes(bytes) => format!("\"\\\\x{}\"", hexadecimal(bytes)),
            Value::List(values) | Value::Tuple(values) => array(values),
        })
        .collect();
    format!("{{{}}}", elements.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordered(sql: &str, values: &[Value]) -> String {
        fill(&Statement::new(sql, Values::Ordered(values.to_vec())), Dialect::Unknown)
    }

    fn text(text: &str) -> Value {
        Value::Text(text.to_string())
    }

    #[test]
    fn a_quote_in_a_value_does_not_end_the_text() {
        assert_eq!(ordered("select ?", &[text("O'Brien")]), "select 'O''Brien';\n");
    }

    #[test]
    fn a_question_mark_in_a_value_is_not_another_place() {
        assert_eq!(ordered("select ?, ?", &[text("why?"), Value::Null]), "select 'why?', NULL;\n");
    }

    #[test]
    fn a_negative_number_does_not_make_a_comment() {
        assert_eq!(ordered("select 5 -?", &[Value::guess("-1")]), "select 5 - -1;\n");
    }

    #[test]
    fn nothing_is_filled_if_the_values_do_not_match_the_places() {
        let filled = ordered("select ?, ?", &[Value::Null]);
        assert_eq!(filled, "-- fillsql: not filled, because it has 2 places and the log has 1 values\nselect ?, ?;\n");
    }

    #[test]
    fn a_statement_that_can_have_lost_its_end_has_a_comment() {
        let note = "-- fillsql: is the statement complete? It does not use 1 of the values in the log\n";
        let two = [Value::guess("1"), Value::guess("2")];
        assert_eq!(ordered("update t set a = $1", &two), format!("{note}update t set a = 1;\n"));
        let named = Values::Named(vec![("p0".to_string(), Value::guess("1"))]);
        assert_eq!(fill(&Statement::new("delete from t", named), Dialect::Unknown), format!("{note}delete from t;\n"));
    }

    #[test]
    fn mysql_needs_two_backslashes() {
        assert_eq!(ordered("select `a` = ?", &[text("C:\\x")]), "select `a` = 'C:\\\\x';\n");
        let filled = ordered("select ?", &[text("C:\\x")]);
        assert_eq!(filled, "-- fillsql: a text has \\ in it: for MySQL, use --mysql\nselect 'C:\\x';\n");
    }

    #[test]
    fn a_list_is_an_array_in_postgresql_and_several_values_elsewhere() {
        let list = [Value::List(vec![text("a'b"), Value::guess("2")])];
        assert_eq!(ordered("select $1", &list), "select '{\"a''b\",2}';\n");
        assert_eq!(ordered("select 1 in (?)", &list), "select 1 in ('a''b', 2);\n");
    }

    #[test]
    fn a_tuple_brings_its_parentheses() {
        let tuple = [Value::Tuple(vec![Value::guess("1"), Value::guess("2")])];
        assert_eq!(ordered("select 1 in %s", &tuple), "select 1 in (1, 2);\n");
    }

    #[test]
    fn a_comment_at_the_end_does_not_hide_the_semicolon() {
        assert_eq!(ordered("select 1 -- one", &[]), "select 1 -- one\n;\n");
    }
}
