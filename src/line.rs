use crate::sql::{is_piece_of_sql, looks_like_sql, starts_with_inner_word};

/// One line of the log, without colours and without the end of the line.
pub struct Line {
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

/// Docker writes nine decimals, without the zeros at the end, and programs up to six: `2023-01-31T19:41:19.273934Z`.
const DOCKER_TIME_LENGTH: usize = "2023-01-31T19:41:19.2739340Z".len();

/// A level is one of the first words of a line: `2024-04-04 07:55:06,591 TRACE [...]`.
const LEVEL_WITHIN: usize = 80;

impl Line {
    pub fn new(raw: &str) -> Line {
        let content = raw.trim_end_matches(['\n', '\r']);
        let clean = without_colours(content);
        // Windows programs can write a byte order mark, which nobody sees.
        let text = without_collector(without_service(clean.trim_start_matches('\u{feff}')));
        let is_full = [content.len(), text.len()].into_iter().any(Line::is_usual_limit);
        Line { text: text.to_string(), has_end: raw.ends_with('\n'), is_full }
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
        is_fence || starts_with_time(text) || (can_have_level && has_level(text))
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

/// Docker Compose writes the name of the service first, `api-1  | SELECT 1`, and Heroku a time and a name:
/// `2021-06-03T16:52:39.457130+00:00 app[web.1]: SELECT 1`.
fn without_service(text: &str) -> &str {
    if let Some((header, rest)) = text.split_once("]: ") {
        let is_heroku = header.split_once(' ').is_some_and(|(time, name)| {
            time.contains('T') && starts_with_time(time) && name.contains('[') && !name.contains(' ')
        });
        return if is_heroku { rest } else { text };
    }
    let Some((name, rest)) = text.split_once(" | ") else {
        return text;
    };
    let name = name.trim_end();
    let is_name = name.starts_with(|letter: char| letter.is_ascii_lowercase())
        && name.chars().all(|letter| letter.is_ascii_alphanumeric() || "_-".contains(letter));
    if is_name {
        rest
    } else {
        text
    }
}

/// What collects the lines of a program can write a time before each one, so that all of them look like a new entry:
/// journald, `Jun 28 02:43:47 host python3[26908]: FROM tags`, and Docker, `2023-01-31T19:41:19.273934099Z FROM post`.
fn without_collector(text: &str) -> &str {
    if let Some((header, rest)) = text.split_once("]: ") {
        let words: Vec<&str> = header.split_whitespace().collect();
        // PostgreSQL needs its header, which has the number of the process, except in the lines that go on with an entry:
        // the server writes a tab before them.
        let is_without_need = |name: &str| !name.starts_with("postgres") || rest.starts_with(['\t', ' ']);
        let is_program = matches!(words[..], [_, _, _, _, name] if name.contains('[') && is_without_need(name));
        if is_program && starts_with_time(text) {
            return rest;
        }
    }
    let Some((time, rest)) = text.split_once(' ') else {
        return text;
    };
    let is_docker_time = time.len() >= DOCKER_TIME_LENGTH && time.ends_with('Z') && time.contains('T');
    if is_docker_time && starts_with_time(time) {
        return rest;
    }
    // `2024-09-23 00:44:19 FROM admins`: no program starts an entry like that.
    let (hour, after_time) = rest.split_once(' ').unwrap_or_default();
    let is_hour = hour.chars().all(|letter| letter.is_ascii_digit() || ":.,".contains(letter));
    if is_hour && starts_with_time(text) && starts_with_inner_word(after_time) {
        after_time
    } else {
        text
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

/// `2024-04-04`, `[13:48:05]`, `16:12:31 INF` or `Apr 18 01:27:47`.
fn starts_with_time(text: &str) -> bool {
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

fn has_level(text: &str) -> bool {
    let end = text.char_indices().nth(LEVEL_WITHIN).map_or(text.len(), |(at, _)| at);
    // `@@ERROR` is a variable of SQL Server.
    let is_separator = |letter: char| !letter.is_alphanumeric() && letter != '@';
    let mut words = text[..end].split(is_separator).filter(|word| !word.is_empty());
    let is_level = |word: &str| LEVELS.iter().any(|level| word.eq_ignore_ascii_case(level));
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
    let is_level = LEVELS.iter().any(|level| group.eq_ignore_ascii_case(level));
    let is_time = group.contains(':') && group.starts_with(|letter: char| letter.is_ascii_digit());
    // `[24-2]` counts the lines of one entry in syslog.
    let is_line_number =
        group.split_once('-').is_some_and(|(a, b)| a.parse::<u64>().is_ok() && b.parse::<u64>().is_ok());
    let is_class = group.contains('.') && !group.contains(' ');
    !group.is_empty() && !is_level && !is_time && !is_line_number && !is_class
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
    fn the_time_of_a_collector_does_not_start_an_entry() {
        for text in [
            "Jun 28 02:43:47 host.local python3[26908]: FROM tags",
            "2023-01-31T19:41:19.273934099Z FROM tags",
            "2024-09-23 00:44:19 FROM tags",
            "api-1  | FROM tags",
            "\u{feff}FROM tags",
        ] {
            assert_eq!(Line::new(text).text, "FROM tags");
        }
        for text in [
            "Apr 18 01:27:47 host postgres[792]: [21-1] LOG:  hello",
            "2024-09-23 00:44:19 [INF] from",
            "2018-04-30 20:14:20,274:INFO:sqlalchemy.engine.base.Engine:SELECT EXISTS (SELECT 1",
        ] {
            assert_eq!(Line::new(text).text, text);
        }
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
