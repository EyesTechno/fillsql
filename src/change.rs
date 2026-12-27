//! Tells if a statement changes data, and looks for signs that it is only a part of what was sent. Half of a
//! `SELECT` is a nuisance, but half of a `DELETE` can empty a table.

use crate::sql::{continues_sql, looks_like_sql, quoted_length, word_length};

/// Words that change something, wherever they are: `WITH old AS (DELETE FROM t ...) SELECT ...`.
const CHANGE_WORDS: &[&str] = &[
    "insert", "update", "delete", "merge", "upsert", "truncate", "drop", "alter", "create", "call", "exec", "execute",
    "grant", "revoke",
];

/// `SELECT ... FOR UPDATE` and `FOR NO KEY UPDATE` change nothing.
const LOCK_WORDS: &[&str] = &["for", "key"];

/// What can come before the `DELETE` or `UPDATE` that starts a statement. `ON DELETE` or `DO UPDATE` do not.
const BEFORE_STATEMENT: &[&str] = &[";", "(", ")", "explain", "analyze", "verbose"];

/// A statement cannot end with one of these.
const UNFINISHED_ENDS: &[&str] = &[
    "(", ",", "=", "<", ">", "+", "-", "|", "select", "distinct", "from", "where", "and", "or", "not", "set", "into",
    "values", "join", "on", "using", "by", "in", "like", "between", "is", "limit", "as", "case", "when", "then",
    "else",
];

#[derive(Debug, PartialEq)]
struct Token<'a> {
    text: &'a str,
    /// How many parentheses are open.
    depth: usize,
}

/// A statement cut in words, marks and texts, without its comments.
struct Tokens<'a> {
    tokens: Vec<Token<'a>>,
    has_open_text: bool,
}

pub fn changes_data(sql: &str) -> bool {
    let tokens = Tokens::read(sql, false).tokens;
    let starts_with_replace = tokens.first().is_some_and(|token| token.is_one_of(&["replace"]));
    let is_change = |at: usize| {
        let is_lock = at > 0 && tokens[at - 1].is_one_of(LOCK_WORDS);
        tokens[at].is_one_of(CHANGE_WORDS) && !is_lock
    };
    starts_with_replace || (0..tokens.len()).any(is_change)
}

/// The `DELETE` or `UPDATE` that has no `WHERE` of its own: one inside a subquery does not count.
pub fn word_without_where(sql: &str) -> Option<&'static str> {
    let mut words = readings(sql).into_iter().map(|reading| reading.word_without_where());
    words.next()?.filter(|_| words.all(|word| word.is_some()))
}

/// Does the statement end in the middle of something, or have `...` in place of a part?
pub fn is_cut(sql: &str) -> bool {
    readings(sql).iter().all(Tokens::are_cut)
}

/// Does the statement need another line, whatever that line is?
pub fn needs_more(sql: &str) -> bool {
    readings(sql).iter().all(|reading| reading.has_open_text || reading.has_unfinished_end())
}

/// Is the end of the statement inside a parenthesis?
pub fn has_open_parenthesis(sql: &str) -> bool {
    readings(sql).iter().all(Tokens::has_open_parenthesis)
}

/// Can this line be the next one of the statement? If not, it is probably of another program that writes in the same log.
pub fn goes_on_with(sql: &str, line: &str) -> bool {
    line.trim().is_empty() || continues_sql(line) || needs_more(sql) || has_open_parenthesis(sql)
}

/// In MySQL `'it\'s'` is one text, and in other databases the text ends before the `s`. With both readings nobody has
/// to know the database.
fn readings(sql: &str) -> Vec<Tokens<'_>> {
    let mut readings = vec![Tokens::read(sql, false)];
    if sql.contains("\\'") || sql.contains("\\\"") {
        readings.push(Tokens::read(sql, true));
    }
    readings
}

impl Token<'_> {
    fn is_one_of(&self, words: &[&str]) -> bool {
        words.iter().any(|word| self.text.eq_ignore_ascii_case(word))
    }
}

impl<'a> Tokens<'a> {
    fn read(sql: &'a str, has_escapes: bool) -> Self {
        let mut tokens = Vec::new();
        let mut has_open_text = false;
        let mut depth = 0;
        let mut at = 0;
        while at < sql.len() {
            let rest = &sql[at..];
            let quoted = if has_escapes { escaped_length(rest) } else { None }.or_else(|| quoted_length(rest));
            let length = quoted.unwrap_or_else(|| plain_length(rest));
            let text = &rest[..length];
            has_open_text |= quoted.is_some() && is_open(text);
            depth = if text == ")" { depth - usize::from(depth > 0) } else { depth };
            let is_comment = quoted.is_some() && text.starts_with(['-', '/']);
            if !is_comment && !text.trim().is_empty() {
                tokens.push(Token { text, depth });
            }
            depth += usize::from(text == "(");
            at += length;
        }
        Tokens { tokens, has_open_text }
    }

    fn are_cut(&self) -> bool {
        let has_dots = self.tokens.iter().any(|token| token.is_one_of(&["...", "…"]));
        // `SELECT "a".` is cut, but the line after it is often of something else, so it does not need more.
        let has_unfinished_name = self.tokens.last().is_some_and(|last| last.text == ".");
        let has_unfinished_end = has_unfinished_name || self.has_unfinished_end();
        self.has_open_text || self.has_open_parenthesis() || has_dots || has_unfinished_end
    }

    fn has_open_parenthesis(&self) -> bool {
        self.tokens.last().is_some_and(|last| last.text == "(" || last.depth > 0)
    }

    fn has_unfinished_end(&self) -> bool {
        // `FOR UPDATE` can be the end of a statement, but not `UPDATE` alone.
        let is_only_a_word = self.tokens.len() == 1 && looks_like_sql(self.tokens[0].text);
        let has_unfinished_word = self.tokens.last().is_some_and(|last| last.is_one_of(UNFINISHED_ENDS));
        is_only_a_word || (has_unfinished_word && !self.ends_with_a_setting())
    }

    /// In `SET NOCOUNT ON` and `PRAGMA foreign_keys = ON`, the last word is a value. In `JOIN t ON` it is not.
    fn ends_with_a_setting(&self) -> bool {
        let is_start = |token: &&Token| token.is_one_of(&["set", "pragma", "join", "insert", "index"]);
        let start = self.tokens.iter().rev().find(is_start);
        self.tokens.last().is_some_and(|last| last.is_one_of(&["on"]))
            && start.is_some_and(|start| start.is_one_of(&["set", "pragma"]))
    }

    fn word_without_where(&self) -> Option<&'static str> {
        let starts_statement = |at: usize| at == 0 || self.tokens[at - 1].is_one_of(BEFORE_STATEMENT);
        ["DELETE", "UPDATE"].into_iter().find(|word| {
            let of_statement = |at: &usize| self.tokens[*at].is_one_of(&[word]) && starts_statement(*at);
            (0..self.tokens.len()).filter(of_statement).any(|at| !self.has_where_after(at))
        })
    }

    fn has_where_after(&self, start: usize) -> bool {
        let depth = self.tokens[start].depth;
        let is_same_statement = |token: &&Token| token.depth >= depth && !(token.depth == depth && token.text == ";");
        let mut tokens = self.tokens[start + 1..].iter().take_while(is_same_statement);
        tokens.any(|token| token.depth == depth && token.is_one_of(&["where"]))
    }
}

/// The length of a text where `\'` does not end it.
fn escaped_length(rest: &str) -> Option<usize> {
    let quote = rest.chars().next().filter(|first| ['\'', '"'].contains(first))?;
    let mut is_escaped = false;
    let end = rest[1..].find(|letter: char| {
        let is_end = letter == quote && !is_escaped;
        is_escaped = letter == '\\' && !is_escaped;
        is_end
    });
    Some(end.map_or(rest.len(), |at| at + 2))
}

fn plain_length(rest: &str) -> usize {
    if rest.starts_with("...") {
        return 3;
    }
    let first_length = rest.chars().next().map_or(1, char::len_utf8);
    word_length(rest).max(first_length)
}

/// Is this a text, a name or a comment that has no end? A comment of one line does not need one.
fn is_open(quoted: &str) -> bool {
    let has_end = |end: &str| quoted.len() >= 2 * end.len() && quoted.ends_with(end);
    match quoted.as_bytes()[0] {
        b'-' => false,
        b'/' => !has_end("*/"),
        b'$' => {
            let tag_length = quoted[1..].find('$').map_or(quoted.len(), |at| at + 2);
            !has_end(&quoted[..tag_length])
        }
        _ => !has_end(&quoted[..1]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_changes_data() {
        for sql in [
            "delete from t",
            "/* a */ UPDATE t SET a = 1",
            "WITH old AS (DELETE FROM t RETURNING *) SELECT * FROM old",
            "SET NOCOUNT ON; INSERT INTO t VALUES (1)",
            "REPLACE INTO t VALUES (1)",
            "EXPLAIN ANALYZE DELETE FROM t",
        ] {
            assert!(changes_data(sql), "{sql}");
        }
        for sql in [
            "SELECT * FROM t WHERE a = 'delete'",
            "select replace(a, 'b', 'c'), updated_at, \"update\" from t -- delete",
            "SELECT * FROM t FOR UPDATE",
            "SELECT * FROM t FOR NO KEY UPDATE",
        ] {
            assert!(!changes_data(sql), "{sql}");
        }
    }

    #[test]
    fn finds_a_change_without_where() {
        for (sql, word) in [
            ("DELETE FROM t", "DELETE"),
            ("update t set a = (select b from c where c.id = t.id)", "UPDATE"),
            ("DELETE FROM t; SELECT 1 WHERE 1 = 1", "DELETE"),
            ("WITH old AS (DELETE FROM t RETURNING *) SELECT * FROM old WHERE a = 1", "DELETE"),
            ("DELETE FROM t -- WHERE a = 1", "DELETE"),
        ] {
            assert_eq!(word_without_where(sql), Some(word), "{sql}");
        }
        for sql in [
            "DELETE FROM t WHERE a = 1",
            "UPDATE t SET a = 'it\\'s' WHERE b = 1",
            "INSERT INTO t VALUES (1) ON CONFLICT (a) DO UPDATE SET b = 2",
            "CREATE TABLE t (a int REFERENCES b ON DELETE CASCADE ON UPDATE CASCADE)",
            "MERGE INTO t USING s ON t.a = s.a WHEN MATCHED THEN UPDATE SET b = 1",
            "SELECT 1",
        ] {
            assert_eq!(word_without_where(sql), None, "{sql}");
        }
    }

    #[test]
    fn knows_when_the_end_is_missing() {
        for sql in [
            "DELETE FROM t WHERE",
            "DELETE FROM t WHERE a IN (1, 2",
            "DELETE FROM t WHERE a = 'on",
            "UPDATE t SET a = 1,",
            "SELECT `t`.`a` FROM `t`.",
            "SELECT a, ... FROM t",
            "UPDATE t SET a = 1 FROM b JOIN c ON",
            "DELETE FROM t /* the",
            "SELECT $a$ one",
        ] {
            assert!(is_cut(sql), "{sql}");
        }
        for sql in [
            "DELETE FROM t WHERE a = 'it\\'s'",
            "DELETE FROM t WHERE a = 'C:\\'",
            "INSERT INTO t VALUES ('...', '(') RETURNING *",
            "SELECT $a$ one ( $a$, '' -- (",
            "SET NOCOUNT ON",
            "PRAGMA foreign_keys = ON",
        ] {
            assert!(!is_cut(sql), "{sql}");
        }
    }

    #[test]
    fn a_text_a_comma_or_a_word_can_need_another_line() {
        for sql in
            ["UPDATE t SET a = 1,", "DELETE FROM t WHERE", "INSERT INTO t VALUES ('one", "SELECT", "UPDATE", "f("]
        {
            assert!(needs_more(sql), "{sql}");
        }
        for sql in ["DELETE FROM t", "SELECT ... FROM t", "SELECT a FROM t WHERE b IN (1", "SELECT a FROM t FOR UPDATE"]
        {
            assert!(!needs_more(sql), "{sql}");
        }
    }
}
