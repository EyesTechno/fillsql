//! The errors of Laravel put the values in the statement without quotes: `where "name" = O'Brien and "id" = 7`. This
//! finds where each text starts and ends, from what a statement can have around a value. A text that looks like SQL can
//! deceive it, so whoever calls it has to say that it is not sure.

use crate::sql::{looks_like_sql, quoted_length, word_length};
use crate::value::{is_number, Value};

const COMPARISONS: &[&str] = &[
    " = ",
    " <> ",
    " != ",
    " < ",
    " > ",
    " <= ",
    " >= ",
    " <=> ",
    " like ",
    " not like ",
    " ilike ",
    " not ilike ",
    " like binary ",
    " regexp ",
    " not regexp ",
];

/// What else can come after the name of a column in a condition.
const OTHER_OPERATORS: &[&str] = &[" in (", " not in (", " between ", " not between ", " is "];

/// What can come after the last condition.
const CLAUSES: &[&str] = &[" order by ", " group by ", " having ", " union ", " for update"];
const NUMBER_CLAUSES: &[&str] = &[" limit ", " offset "];

/// What can come after the rows of an `insert`.
const INSERT_CLAUSES: &[&str] = &[" on duplicate key update ", " on conflict ", " returning "];

const LIST_START: &str = " in (";
const ROWS_START: &str = " values (";
const ROW_SEPARATOR: &str = "), (";
const RANGE_START: &str = " between ";
const AND: &str = " and ";
const SEPARATOR: &str = ", ";

const KEYWORDS: &[&str] = &["null", "true", "false", "default", "current_timestamp"];

/// A statement with a `?` in the place of each text, and the values for these places.
#[derive(Debug, Default, PartialEq)]
pub struct Unquoted {
    pub sql: String,
    pub values: Vec<Value>,
}

/// Returns nothing if a row of an `insert` has more values than columns, which is what a text with a comma does.
pub fn read(sql: &str) -> Option<Unquoted> {
    let mut read = Unquoted::default();
    let mut rest = sql;
    while !rest.is_empty() {
        if let Some(after) = strip_word(rest, ROWS_START) {
            read.sql.push_str(ROWS_START);
            rest = read.add_rows(after, count_columns(&sql[..sql.len() - rest.len()]))?;
        } else if let Some(after) = strip_word(rest, LIST_START).filter(|after| !looks_like_sql(after)) {
            read.sql.push_str(LIST_START);
            rest = read.add_list(after);
        } else if let Some(after) = strip_word(rest, RANGE_START) {
            read.sql.push_str(RANGE_START);
            rest = read.add_range(after);
        } else if let Some((comparison, after)) = strip_one_of(rest, COMPARISONS) {
            read.sql.push_str(comparison);
            rest = read.add_value_of(after);
        } else {
            rest = read.add_sql(rest);
        }
    }
    Some(read)
}

impl Unquoted {
    /// Takes the next name, text, word or mark, and returns what follows it.
    fn add_sql<'a>(&mut self, text: &'a str) -> &'a str {
        let first_length = text.chars().next().map_or(1, char::len_utf8);
        let length = quoted_length(text).unwrap_or_else(|| word_length(text).max(first_length));
        if text.starts_with('?') {
            self.values.push(Value::Missing);
        }
        self.sql.push_str(&text[..length]);
        &text[length..]
    }

    fn add_value_of<'a>(&mut self, text: &'a str) -> &'a str {
        // Out of any parenthesis, the one of `:)` is part of the text.
        let is_inside = self.sql.matches('(').count() > self.sql.matches(')').count();
        let value = text[..end_of_value(text, is_inside)].trim_end();
        // Laravel puts every name between quotes, so after one of them `mail.host` is a text and not a column.
        let is_text = self.sql.trim_end_matches([' ', '=']).ends_with(['"', '`', ']']) && is_bare_path(value);
        if is_text {
            self.add_text(value);
        } else {
            self.add_value(value);
        }
        &text[value.len()..]
    }

    fn add_range<'a>(&mut self, text: &'a str) -> &'a str {
        let Some((start, after)) = text.split_once(AND) else {
            return self.add_value_of(text);
        };
        self.add_value(start);
        self.sql.push_str(AND);
        self.add_value_of(after)
    }

    fn add_list<'a>(&mut self, text: &'a str) -> &'a str {
        let (list, rest) = text.split_at(text.find(')').unwrap_or(text.len()));
        self.add_values(list);
        rest
    }

    fn add_rows<'a>(&mut self, text: &'a str, columns: usize) -> Option<&'a str> {
        let clauses = text.char_indices().map(|(at, _)| at);
        let end = clauses.into_iter().find(|at| strip_one_of(&text[*at..], INSERT_CLAUSES).is_some());
        let (rows, rest) = text.split_at(end.unwrap_or(text.len()));
        for (index, row) in rows.trim_end().strip_suffix(')')?.split(ROW_SEPARATOR).enumerate() {
            if row.split(SEPARATOR).count() != columns {
                return None;
            }
            self.sql.push_str(if index == 0 { "" } else { ROW_SEPARATOR });
            self.add_values(row);
        }
        self.sql.push(')');
        Some(rest)
    }

    fn add_values(&mut self, list: &str) {
        for (index, value) in list.split(SEPARATOR).enumerate() {
            self.sql.push_str(if index == 0 { "" } else { SEPARATOR });
            self.add_value(value);
        }
    }

    fn add_value(&mut self, value: &str) {
        if is_sql(value) {
            self.sql.push_str(value);
        } else {
            self.add_text(value);
        }
    }

    fn add_text(&mut self, value: &str) {
        self.sql.push('?');
        // A null stays as a `?`, and a false is an empty text.
        let is_hidden = ["", "?"].contains(&value);
        self.values.push(if is_hidden { Value::Missing } else { Value::Text(value.to_string()) });
    }
}

/// Can this be in a statement as it is? A number, a word such as `null`, a column, a text with quotes or `now()`.
fn is_sql(value: &str) -> bool {
    let is_quoted = value.len() > 1 && value.starts_with('\'') && value.ends_with('\'');
    let is_keyword = KEYWORDS.iter().any(|word| value.eq_ignore_ascii_case(word));
    // A word alone, such as `active`, is a text.
    let is_column_or_call = name_length(value) == value.len() && value.contains(['.', '(', '"', '`', '[']);
    is_number(value)
        || is_keyword
        || is_quoted
        || is_column_or_call
        || (value.starts_with('(') && looks_like_sql(value))
}

/// `mail.host`, but not `1.5` or `now()`
fn is_bare_path(value: &str) -> bool {
    let is_path = value.split('.').all(|part| !part.is_empty() && word_length(part) == part.len());
    value.contains('.') && is_path && !is_number(value)
}

fn end_of_value(text: &str, is_inside_parenthesis: bool) -> usize {
    let quoted = quoted_length(text).filter(|_| text.starts_with('\''));
    let mut open = 0;
    for (at, letter) in text.char_indices().skip_while(|(at, _)| quoted.is_some_and(|length| *at < length)) {
        match letter {
            '(' => open += 1,
            ')' if open > 0 => open -= 1,
            ')' if is_inside_parenthesis => return at,
            ' ' | '\n' | ',' if ends_value(&text[at..]) => return at,
            _ => {}
        }
    }
    text.len()
}

/// `, "b" = `, ` and "b" like `, ` where "b" in (`, ` limit 5` or ` order by `
fn ends_value(text: &str) -> bool {
    if let Some(after) = text.strip_prefix(SEPARATOR) {
        return after[name_length(after)..].starts_with(" = ") && name_length(after) > 0;
    }
    if let Some((_, after)) = strip_one_of(text, &[AND, " or ", " where "]) {
        return starts_condition(after);
    }
    if let Some((_, after)) = strip_one_of(text, NUMBER_CLAUSES) {
        return after.starts_with(|letter: char| letter.is_ascii_digit());
    }
    strip_one_of(text, CLAUSES).is_some()
}

fn starts_condition(text: &str) -> bool {
    if text.starts_with('(') || strip_one_of(text, &["not ", "exists "]).is_some() {
        return true;
    }
    let after_name = &text[name_length(text)..];
    after_name.len() < text.len()
        && [COMPARISONS, OTHER_OPERATORS].iter().any(|operators| strip_one_of(after_name, operators).is_some())
}

/// The length of `"users"."id"`, `users.id`, `[id]` or `date("born")`.
fn name_length(text: &str) -> usize {
    let mut length = 0;
    loop {
        let rest = &text[length..];
        let part = match rest.chars().next() {
            Some('"' | '`') => quoted_length(rest).unwrap_or(0),
            // `["a"]` and `[1,2]` are JSON.
            Some('[') => rest.find(']').filter(|at| !rest[..*at].contains(['"', ','])).map_or(0, |at| at + 1),
            _ => word_length(rest),
        };
        length += part;
        let after = &text[length..];
        if part > 0 && after.starts_with('(') {
            return length + after.find(')').map_or(0, |at| at + 1);
        }
        if part == 0 || !after.starts_with('.') {
            return length;
        }
        length += 1;
    }
}

/// How many columns has the list at the end of this text?
fn count_columns(before_values: &str) -> usize {
    before_values.rsplit_once('(').map_or(0, |(_, columns)| columns.split(',').count())
}

fn strip_one_of<'a>(text: &'a str, words: &[&'static str]) -> Option<(&'static str, &'a str)> {
    words.iter().find_map(|word| strip_word(text, word).map(|after| (*word, after)))
}

/// `strip_prefix`, in capitals or not, and with a new line in the place of a space.
fn strip_word<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let is_same = |(letter, expected): (u8, u8)| {
        letter.eq_ignore_ascii_case(&expected) || (expected == b' ' && letter.is_ascii_whitespace())
    };
    let is_start = text.len() >= word.len() && text.bytes().zip(word.bytes()).all(is_same);
    is_start.then(|| &text[word.len()..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn check(sql: &str, expected: &str, texts: &[&str]) {
        let read = read(sql).unwrap();
        assert_eq!(read.sql, expected);
        let values =
            texts.iter().map(|text| if text.is_empty() { Value::Missing } else { Value::Text(text.to_string()) });
        assert_eq!(read.values, values.collect::<Vec<_>>());
    }

    #[test]
    fn a_text_ends_where_a_condition_or_a_clause_starts() {
        check(
            r#"select 1 from "t" where "a" = O'Brien and Sons and "b" = 7 or "t"."c" like %x (y)% order by 1 limit 1"#,
            r#"select 1 from "t" where "a" = ? and "b" = 7 or "t"."c" like ? order by 1 limit 1"#,
            &["O'Brien and Sons", "%x (y)%"],
        );
        check(
            "SELECT * FROM t WHERE a = no limit OR b = x y",
            "SELECT * FROM t WHERE a = ? OR b = ?",
            &["no limit", "x y"],
        );
    }

    #[test]
    fn a_text_with_a_dot_is_a_column_only_if_the_other_names_have_no_quotes() {
        check("select 1 where `a` = mail.host limit 1", "select 1 where `a` = ? limit 1", &["mail.host"]);
        check(
            "select 1\nwhere a = b.c\nand d = x\n  and e = 1",
            "select 1\nwhere a = b.c\nand d = ?\n  and e = 1",
            &["x"],
        );
    }

    #[test]
    fn lists_ranges_and_subqueries() {
        check(
            r#"select 1 where "a" in (x, 2, z) and "b" between 2024-01-01 and 2024-02-01 and "c" = d"#,
            r#"select 1 where "a" in (?, 2, ?) and "b" between ? and ? and "c" = ?"#,
            &["x", "z", "2024-01-01", "2024-02-01", "d"],
        );
        check(
            r#"select 1 where "a" between x and y and "c" in (select "d" from "e" where "f" = g)"#,
            r#"select 1 where "a" between ? and ? and "c" in (select "d" from "e" where "f" = ?)"#,
            &["x", "y", "g"],
        );
    }

    #[test]
    fn changes() {
        check(
            "update `t` set `a` = x, y, `b` = ?, `c` =  where `d` = 5",
            "update `t` set `a` = ?, `b` = ?, `c` = ? where `d` = 5",
            &["x, y", "", ""],
        );
        check(
            "insert into `t` (`a`, `b`) values (x, 1), (y z, ?) on duplicate key update `a` = values(`a`)",
            "insert into `t` (`a`, `b`) values (?, 1), (?, ?) on duplicate key update `a` = values(`a`)",
            &["x", "y z", ""],
        );
        assert_eq!(read("insert into `t` (`a`, `b`) values (x, y, 1)"), None);
    }

    #[test]
    fn what_is_sql_already_stays() {
        for sql in [
            r#"select * from "a" join "b" on "a"."id" = "b"."a_id" where a.c = b.d and "e" = 'it''s' and "f" = now()"#,
            r#"select 1 where "a" is null and "b" = 1.5 and (select count(*) from "t") > 3"#,
        ] {
            check(sql, sql, &[]);
        }
    }
}
