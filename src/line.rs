use crate::collector::{self, Collected};
use crate::sql::{is_piece_of_sql, looks_like_sql, starts_with_inner_word};

/// One line of the log, without colours and without the end of the line.
pub struct Line {
    /// The name of the program that wrote it, if the log has the ones of several.
    pub program: String,
    pub text: String,
    /// The log can end in the middle of its last line.
    pub has_end: bool,
    /// It is as long as the longest line that some loggers write, so it can have lost its end.
    pub is_full: bool,
}

/// Syslog, Docker, terminals and many loggers cut a line at one of these lengths, some of them with the line break or
/// a zero as the last one.
const USUAL_LIMITS: &[usize] = &[1024, 2048, 4096, 8192, 16384, 32768, 65536];

const LEVELS: &[&str] = &[
    "trace",
    "debug",
    "info",
    "warn",
    "warning",
    "error",
    "fatal",
    "log",
    "detail",
    "statement",
    "hint",
    "context",
    "inf",
    "dbg",
    "dbug",
    "wrn",
    "err",
    "fail",
    "debg",
    "crit",
    "vrb",
    "trc",
];

/// A level is one of the first words of a line: `2024-04-04 07:55:06,591 TRACE [...]`.
const LEVEL_WITHIN: usize = 80;

impl Line {
    pub fn new(raw: &str) -> Line {
        let content = raw.trim_end_matches(['\n', '\r']);
        let clean = without_colours(content);
        // Windows programs can write a byte order mark, which nobody sees.
        let Collected { program, text } = collector::split(clean.trim_start_matches('\u{feff}'));
        let is_full = [content.len(), text.len()].into_iter().any(Line::is_usual_limit);
        Line { program: program.to_string(), text: text.to_string(), has_end: raw.ends_with('\n'), is_full }
    }

    pub fn is_usual_limit(length: usize) -> bool {
        USUAL_LIMITS.iter().any(|limit| (limit - 1..=*limit).contains(&length))
    }

    /// Does this line begin a new entry of the log, or go on with the one before?
    pub fn starts_entry(&self) -> bool {
        let text = self.text.trim_start_matches(['>', ' ', '`']);
        let is_fence = self.text.starts_with("```");
        // `WHERE level = 'ERROR'` has no level.
        let can_have_level = !self.text.starts_with('\t') && !is_piece_of_sql(text);
        is_fence || starts_with_time(after_name(text)) || (can_have_level && has_level(text))
    }

    /// Is this the rest of a statement? It matters if no statement was waiting for it.
    pub fn is_loose_sql(&self) -> bool {
        starts_with_inner_word(&self.text) && !self.starts_entry()
    }

    /// A value with a line break ends at the latest where a line has a time: a level could be part of the value.
    pub fn has_time(&self) -> bool {
        starts_with_time(&self.text)
    }

    /// What follows a marker such as the name of the logger, without ` : `, ` - ` or `[thread]`.
    pub fn message_after(&self, marker: &str) -> Option<&str> {
        let (_, after) = self.text.split_once(marker)?;
        Some(split_groups(after).1)
    }

    /// Tells the threads of a program apart, from what is before the message.
    pub fn thread_before(&self, message: &str) -> String {
        thread_of(self.text.split(message).next().unwrap_or_default())
    }

    /// The same for a logger that can come before the thread: `[org.hibernate.SQL] (executor-thread-7) select 1`.
    pub fn thread_around(&self, logger: &str) -> String {
        let message = self.message_after(logger).unwrap_or_default();
        thread_of(&self.text[..self.text.len() - message.len()].replace(logger, ""))
    }
}

fn without_colours(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("\u{1b}[") {
        clean.push_str(before);
        let end = after.find(|letter: char| letter.is_ascii_alphabetic()).map_or(after.len(), |at| at + 1);
        rest = &after[end..];
    }
    clean.push_str(rest);
    clean
}

/// Some programs write their name before the time: `[Kavita] [2026-03-10 01:04:36.629 +01:00  1] [Fatal]`.
fn after_name(text: &str) -> &str {
    let name_and_rest = text.strip_prefix('[').and_then(|text| text.split_once("] ["));
    name_and_rest.filter(|(name, _)| name.chars().all(char::is_alphanumeric)).map_or(text, |(_, rest)| rest)
}

/// `2024-04-04`, `[13:48:05]`, `16:12:31 INF` or `Apr 18 01:27:47`.
pub fn starts_with_time(text: &str) -> bool {
    let start: String = text.trim_start_matches('[').chars().take(8).collect();
    let has_mark = start.contains([':', '-', '/', '.']);
    let is_numeric = start.chars().all(|letter| letter.is_ascii_digit() || ":-/.".contains(letter));
    let is_syslog = {
        let mut words = text.split_whitespace().skip(1);
        let day_is_number = words.next().is_some_and(|day| day.parse::<u8>().is_ok());
        day_is_number && words.next().is_some_and(|time| time.len() >= 8 && time.as_bytes()[2] == b':')
    };
    (start.len() == 8 && has_mark && is_numeric) || is_syslog
}

pub fn is_level(word: &str) -> bool {
    LEVELS.iter().any(|level| word.eq_ignore_ascii_case(level))
}

fn has_level(text: &str) -> bool {
    let end = text.char_indices().nth(LEVEL_WITHIN).map_or(text.len(), |(at, _)| at);
    // `@@ERROR` is a variable of SQL Server.
    let is_separator = |letter: char| !letter.is_alphanumeric() && letter != '@';
    let mut words = text[..end].split(is_separator).filter(|word| !word.is_empty());
    let is_upper_level = |word: &str| word.chars().all(|letter| letter.is_ascii_uppercase()) && is_level(word);
    let starts_with_level = words.next().is_some_and(is_level) && !text.starts_with(char::is_whitespace);
    (starts_with_level && text.contains(':')) || words.any(is_upper_level)
}

fn skip_separators(text: &str) -> &str {
    text.trim_start_matches([' ', ':', '-', ']', '|', '\t', '>'])
}

/// `select 1` in ` [(null)] - select 1`, which follows the name of a logger.
pub fn without_groups(text: &str) -> &str {
    split_groups(text).1
}

/// Takes `[thread]` or `(thread)` from the start, but not the `(` of `(select ...)`.
fn split_groups(text: &str) -> (Vec<&str>, &str) {
    let mut names = Vec::new();
    let mut rest = skip_separators(text);
    loop {
        let group = match rest.strip_prefix('[') {
            Some(inside) => inside.split_once(']'),
            None => rest.strip_prefix('(').and_then(|inside| inside.split_once(')')),
        };
        match group {
            Some((name, after)) if !looks_like_sql(name) => {
                names.push(name.trim());
                rest = skip_separators(after);
            }
            _ => return (names, rest),
        }
    }
}

/// The texts in brackets that are not a time, a level or a class.
fn thread_of(header: &str) -> String {
    let all = groups(header, '[', ']').chain(groups(header, '(', ')'));
    all.filter(|name| is_thread_name(name)).collect::<Vec<_>>().join(" ")
}

/// The texts between two marks.
fn groups(text: &str, start: char, end: char) -> impl Iterator<Item = &str> {
    text.split(start).skip(1).filter_map(move |rest| rest.split_once(end)).map(|(inside, _)| inside.trim())
}

fn is_thread_name(group: &str) -> bool {
    let is_time = group.contains(':') && group.starts_with(|letter: char| letter.is_ascii_digit());
    // `[24-2]` counts the lines of one entry in syslog.
    let is_line_number =
        group.split_once('-').is_some_and(|(a, b)| a.parse::<u64>().is_ok() && b.parse::<u64>().is_ok());
    let is_class = group.contains('.') && !group.contains(' ');
    !group.is_empty() && !is_level(group) && !is_time && !is_line_number && !is_class
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_starts_with_a_time_or_a_level() {
        for text in [
            "2021-04-20 18:36:00.987 DEBUG 12724 --- [nio-8080-exec-7] org.hibernate.SQL : select 1",
            "[13:48:05] [INF] [231] Microsoft.AspNetCore: hello",
            "Apr 18 01:27:47.855 host postgres[792]: [21-1] LOG:  hello",
            "INFO:sqlalchemy.engine.Engine:COMMIT",
            "info: Microsoft.EntityFrameworkCore.Database.Command[20101]",
        ] {
            assert!(Line::new(text).starts_entry(), "{text}");
        }
    }

    #[test]
    fn a_byte_order_mark_is_not_part_of_the_line() {
        assert_eq!(Line::new("\u{feff}FROM tags").text, "FROM tags");
    }

    #[test]
    fn a_line_of_sql_goes_on_with_the_entry() {
        for text in ["FROM team", "    select", "WHERE log.error = 1", "SELECT u.\"Id\"", "\tid INTEGER NOT NULL, "] {
            assert!(!Line::new(text).starts_entry(), "{text}");
        }
    }

    #[test]
    fn the_thread_is_what_is_in_brackets() {
        let line = Line::new("2024-04-04 07:55:06,591 TRACE [org.hibernate.orm.jdbc.bind] (worker-7) binding");
        assert_eq!(line.thread_around("org.hibernate.orm.jdbc.bind"), "worker-7");
        let line = Line::new("2021-04-20 TRACE 12 --- [ nio-7] o.h.type.descriptor.sql.BasicBinder : binding");
        assert_eq!(line.thread_before("binding"), "nio-7");
    }
}
