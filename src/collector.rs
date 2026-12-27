//! Docker Compose, Heroku and journald join the lines of several programs, and write before each one whose it is. This
//! takes that out of the line, and also the time that they write.

use crate::line::{is_level, starts_with_time};
use crate::sql::starts_with_inner_word;

pub struct Collected<'a> {
    /// The name of the program that wrote the line, as `api-1` or `python3[26908`, or nothing if the log does not say it.
    pub program: &'a str,
    pub text: &'a str,
}

/// Docker writes nine decimals, without the zeros at the end, and programs up to six: `2023-01-31T19:41:19.273934Z`.
const DOCKER_TIME_LENGTH: usize = "2023-01-31T19:41:19.2739340Z".len();

/// The end of the name and the number of a process: `python3[26908]: `.
const PROCESS_END: &str = "]: ";

/// All its processes are one program here, because their lines are told apart by their own header.
const POSTGRESQL: &str = "postgres";

pub fn split(text: &str) -> Collected<'_> {
    let service = split_heroku(text).or_else(|| split_compose(text)).unwrap_or(Collected { program: "", text });
    let process = split_journald(service.text).unwrap_or(Collected { program: "", text: service.text });
    let program = if service.program.is_empty() { process.program } else { service.program };
    Collected { program, text: without_time(process.text) }
}

/// `2021-06-03T16:52:39.457130+00:00 app[web.1]: SELECT 1`
fn split_heroku(text: &str) -> Option<Collected<'_>> {
    let (header, text) = text.split_once(PROCESS_END)?;
    let (time, program) = header.split_once(' ')?;
    let is_heroku = time.contains('T') && starts_with_time(time) && has_process(program) && !program.contains(' ');
    is_heroku.then_some(Collected { program, text })
}

/// `app[web.1`, but not the level of `2025-08-25T08:10:09.594Z [error]: Failed query`.
fn has_process(program: &str) -> bool {
    program.find('[').is_some_and(|at| at > 0)
}

/// `api-1  | SELECT 1`, but not `debug | SELECT 1`. A log that somebody pasted can have spaces before the name.
fn split_compose(text: &str) -> Option<Collected<'_>> {
    let (name, rest) = text.split_once(" | ")?;
    let program = name.trim();
    let is_name = program.starts_with(|letter: char| letter.is_ascii_lowercase())
        && program.chars().all(|letter| letter.is_ascii_alphanumeric() || "_-".contains(letter));
    let program = if is_level(program) { "" } else { program };
    is_name.then_some(Collected { program, text: rest })
}

/// `Jun 28 02:43:47 host python3[26908]: FROM tags`
fn split_journald(text: &str) -> Option<Collected<'_>> {
    let (header, rest) = text.split_once(PROCESS_END)?;
    let words: Vec<&str> = header.split_whitespace().collect();
    let [_, _, _, _, program] = words[..] else {
        return None;
    };
    if !has_process(program) || !starts_with_time(text) {
        return None;
    }
    if !program.starts_with(POSTGRESQL) {
        return Some(Collected { program, text: rest });
    }
    // PostgreSQL needs its header, which has the number of the process, except in the lines that go on with an entry:
    // the server writes a tab before them.
    let text = if rest.starts_with(['\t', ' ']) { rest } else { text };
    Some(Collected { program: POSTGRESQL, text })
}

/// With a time before each one, all the lines would look like a new entry: `2023-01-31T19:41:19.273934099Z FROM post`.
fn without_time(text: &str) -> &str {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn check(line: &str, program: &str, text: &str) {
        let collected = split(line);
        assert_eq!((collected.program, collected.text), (program, text));
    }

    #[test]
    fn takes_the_name_of_the_program_out_of_the_line() {
        check("api-1  | FROM tags", "api-1", "FROM tags");
        check("    api-1  | FROM tags", "api-1", "FROM tags");
        check("2021-06-03T16:52:39.457130+00:00 app[web.1]: FROM tags", "app[web.1", "FROM tags");
        check("Jun 28 02:43:47 host.local python3[26908]: FROM tags", "python3[26908", "FROM tags");
        check("Apr 18 01:27:47 host postgres[792]: \tFROM tags", "postgres", "\tFROM tags");
    }

    #[test]
    fn the_header_of_postgresql_stays_in_its_line() {
        let line = "Apr 18 01:27:47 host postgres[792]: [21-1] LOG:  hello";
        check(line, "postgres", line);
    }

    #[test]
    fn a_level_is_not_the_name_of_a_program() {
        check("debug | FROM tags", "", "FROM tags");
        let line = "2025-08-25T08:10:09.594Z [error]: Failed query: delete from tags";
        check(line, "", line);
    }

    #[test]
    fn takes_out_the_time_of_a_line_that_goes_on() {
        check("2023-01-31T19:41:19.273934099Z FROM tags", "", "FROM tags");
        check("2024-09-23 00:44:19 FROM tags", "", "FROM tags");
    }

    #[test]
    fn other_lines_stay_as_they_are() {
        for line in [
            "2024-09-23 00:44:19 [INF] from",
            "2018-04-30 20:14:20,274:INFO:sqlalchemy.engine.base.Engine:SELECT EXISTS (SELECT 1",
        ] {
            check(line, "", line);
        }
    }
}
