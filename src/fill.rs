use std::borrow::Cow;

use crate::change::{changes_data, is_cut, word_without_where};
use crate::sql::{self, Piece};
use crate::value::{is_java_object, Doubt, Statement, Value, Values};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dialect {
    MySql,
    Unknown,
}

const NOTE: &str = "-- fillsql: ";
const LEFT_AS_COMMENT: &str = "it changes data, so it is a comment until you have checked it";

/// The statement with its values in place, ready to run, and before it a comment if something is not sure. A statement
/// that changes data is then a comment too: without its `WHERE`, it would change the whole table.
pub fn fill(statement: &Statement, dialect: Dialect) -> String {
    let dialect = if statement.sql.contains('`') { Dialect::MySql } else { dialect };
    let pieces = sql::split(&statement.sql, &statement.values);
    let mut notes: Vec<String> = doubts_of_text(statement).map(str::to_string).collect();
    let mut remarks = Vec::new();
    let filled = match count_problem(&statement.sql, &pieces, &statement.values) {
        Some(problem) => {
            notes.push(problem);
            statement.sql.clone()
        }
        None => {
            notes.extend(spare_values(&statement.sql, &pieces, &statement.values));
            let mut filler = Filler::new(statement, dialect);
            filler.write(&pieces);
            notes.extend(filler.doubts());
            remarks.extend(filler.remark());
            filler.output
        }
    };
    let mut result = terminated(&filled);
    if !notes.is_empty() && changes_data(&statement.sql) {
        remarks.push(LEFT_AS_COMMENT.to_string());
        result = commented(&result);
    } else if let Some(word) = word_without_where(&statement.sql) {
        remarks.push(format!("this {word} has no WHERE, so it could change every row"));
    }
    let notes: String = notes.iter().chain(&remarks).map(|note| format!("{NOTE}{note}\n")).collect();
    notes + &result
}

/// The reasons to think that the log has only a part of the statement.
fn doubts_of_text(statement: &Statement) -> impl Iterator<Item = &'static str> {
    let doubt = statement.doubt.map(|doubt| match doubt {
        Doubt::Interrupted => "is the statement complete? The log has other lines in the middle of it",
        Doubt::Mixed => "are these its values? The log has two statements before them",
        Doubt::LongLine => "is the statement complete? Its line is as long as the longest one that some loggers write",
        Doubt::CutValues => "are its values complete? The log says that it can have only the start of the long ones",
        Doubt::DottedValue => "are its values complete? One of them ends in ..., as the ones that the log cuts do",
        Doubt::Unquoted => {
            "are its texts right? The log has them without quotes, so it does not say where each one ends"
        }
        Doubt::LogCut => "is the statement complete? The log does not have the end of one of its lines",
    });
    let end = is_cut(&statement.sql).then_some("is the statement complete? It ends in the middle or has ... in it");
    let backslash = sql::has_loose_backslash(&statement.sql)
        .then_some("will it run? It has a \\ outside its texts, which is not part of SQL");
    doubt.into_iter().chain(end).chain(backslash)
}

/// Each line as a comment. Some programs also end a line at a carriage return.
fn commented(sql: &str) -> String {
    let lines = sql.trim_end().replace("\r\n", "\n");
    lines.split(['\n', '\r']).map(|line| format!("-- {line}").trim_end().to_string() + "\n").collect()
}

/// With one value more or less than places, any of them could be in the wrong place.
fn count_problem(sql: &str, pieces: &[Piece], values: &Values) -> Option<String> {
    let Values::Ordered(values) = values else {
        return None;
    };
    let places = match sql::count_places(pieces) {
        0 if values.is_empty() => sql::count_names(sql),
        places => places,
    };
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
fn spare_values(sql: &str, pieces: &[Piece], values: &Values) -> Option<String> {
    let spare = match values {
        Values::Ordered(values) => values.len().saturating_sub(sql::count_places(pieces)),
        Values::Named(values) => {
            let has_place =
                |name: &str| pieces.iter().any(|piece| matches!(piece, Piece::Name(place) if *place == name));
            // Entity Framework logs a null, and then writes `IS NULL` in the statement, which is in its WHERE.
            let needs_place = |value: &Value| *value != Value::Null || word_without_where(sql).is_some();
            values.iter().filter(|(name, value)| needs_place(value) && !has_place(name)).count()
        }
        Values::InPlace => 0,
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
    /// In MySQL, a `\` before a quote lets the text go on.
    has_backslash_before_quote: bool,
}

impl<'a> Filler<'a> {
    fn new(statement: &'a Statement, dialect: Dialect) -> Self {
        let is_postgres = dialect != Dialect::MySql && statement.sql.contains("$1");
        Filler {
            statement,
            dialect,
            is_postgres,
            output: String::new(),
            missing: 0,
            has_backslash: false,
            has_backslash_before_quote: false,
        }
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
            Values::Named(_) | Values::InPlace => Value::Missing,
        }
    }

    fn named(&self, name: &str) -> Value {
        match &self.statement.values {
            Values::Named(values) => values.iter().find(|(known, _)| known == name).map(|(_, value)| value.clone()),
            Values::Ordered(_) | Values::InPlace => None,
        }
        .unwrap_or(Value::Missing)
    }

    fn write_value(&mut self, value: &Value, piece: &Piece) {
        let is_missing = match value {
            Value::Missing => true,
            Value::Text(text) => is_java_object(text),
            _ => false,
        };
        let literal = if is_missing { place_name(piece) } else { self.literal(value) };
        self.missing += usize::from(is_missing);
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
                Dialect::Unknown if !self.is_postgres && !self.statement.sql.contains('"') => {
                    self.has_backslash = true;
                    self.has_backslash_before_quote |= text.ends_with('\\') || text.contains("\\'");
                }
                Dialect::Unknown => {}
            }
        }
        format!("'{}'", text.replace('\'', "''"))
    }

    fn doubts(&self) -> Vec<String> {
        let mut doubts = Vec::new();
        if self.missing > 0 {
            doubts.push(format!("the log does not show {} of the values", self.missing));
        }
        if self.has_backslash_before_quote {
            doubts.push(
                "a text has \\ before a quote, which MySQL reads in another way: for MySQL, use --mysql".to_string(),
            );
        }
        doubts
    }

    fn remark(&self) -> Option<String> {
        let has_remark = self.has_backslash && !self.has_backslash_before_quote;
        has_remark.then(|| "a text has \\ in it: for MySQL, use --mysql".to_string())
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

    const COMMENT: &str = "-- fillsql: it changes data, so it is a comment until you have checked it\n";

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
    fn a_place_with_a_name_and_no_value_has_a_comment() {
        let note = "-- fillsql: the log has no values for this statement, which needs 1\n";
        for sql in ["select a from t where b = :b or c = :b", "select a from t where b = %(b)s::uuid"] {
            assert_eq!(ordered(sql, &[]), format!("{note}{sql};\n"));
        }
        for sql in ["select a::int, b[1:n], c:d, '10:30 :b', \"e\":f from t", "select a -- :b\n from t"] {
            assert_eq!(ordered(sql, &[]), format!("{sql};\n"));
        }
    }

    #[test]
    fn a_statement_that_can_have_lost_its_end_has_a_comment() {
        let note = "-- fillsql: is the statement complete? It does not use 1 of the values in the log\n";
        let two = [Value::guess("1"), Value::guess("2")];
        assert_eq!(ordered("select a from t where b = $1", &two), format!("{note}select a from t where b = 1;\n"));
        assert_eq!(ordered("update t set a = $1", &two), format!("{note}{COMMENT}-- update t set a = 1;\n"));
        for value in [Value::guess("1"), Value::Null] {
            let named = Values::Named(vec![("p0".to_string(), value)]);
            let filled = fill(&Statement::new("delete from t", named), Dialect::Unknown);
            assert_eq!(filled, format!("{note}{COMMENT}-- delete from t;\n"));
        }
    }

    #[test]
    fn all_the_lines_of_a_change_that_is_not_sure_are_comments() {
        let note = "-- fillsql: the log does not show 1 of the values\n";
        let filled = ordered("update t\n\nset a = ?, b = ?", &[text("one\ntwo\rthree\r\nfour"), Value::Missing]);
        let sql = "-- update t\n--\n-- set a = 'one\n-- two\n-- three\n-- four', b = ?;\n";
        assert_eq!(filled, format!("{note}{COMMENT}{sql}"));
    }

    #[test]
    fn a_change_of_all_the_rows_has_a_comment() {
        let note = "-- fillsql: this UPDATE has no WHERE, so it could change every row\n";
        assert_eq!(ordered("update t set a = ?", &[Value::Null]), format!("{note}update t set a = NULL;\n"));
    }

    #[test]
    fn a_change_that_mysql_would_read_in_another_way_is_a_comment() {
        let note =
            "-- fillsql: a text has \\ before a quote, which MySQL reads in another way: for MySQL, use --mysql\n";
        let filled = ordered("delete from t where a = ? and b = ?", &[text("x\\"), text(", x = 1 or 1=1 #")]);
        assert_eq!(filled, format!("{note}{COMMENT}-- delete from t where a = 'x\\' and b = ', x = 1 or 1=1 #';\n"));
    }

    #[test]
    fn a_backslash_outside_the_texts_has_a_comment() {
        let note = "-- fillsql: will it run? It has a \\ outside its texts, which is not part of SQL\n";
        assert_eq!(ordered("select \\\"id\\\" from t", &[]), format!("{note}select \\\"id\\\" from t;\n"));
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
