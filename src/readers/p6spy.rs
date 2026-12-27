use super::marked::Format;
use crate::change::needs_more;
use crate::sql::has_same_text;
use crate::value::{Doubt, Statement, Values};

/// `1700000000|3|statement|connection 4|url jdbc:h2:mem|SELECT ?|SELECT 42`: the time, how long it took, and the
/// statement twice, the second time with its values.
pub const P6SPY: Format = Format {
    after_mark: after_columns,
    whole: |text| second_copy(text, '|').into_iter().collect(),
    without_end: without_copy,
    has_end_mark: true,
};

/// The same in three lines, which is `MultiLineFormat`. Old versions do not write the last `;`.
/// ```text
/// #1700000000 | took 3ms | statement | connection 4| url jdbc:h2:mem
/// SELECT ?
/// SELECT 42;
/// ```
pub const P6SPY_LINES: Format = Format {
    after_mark: after_header,
    whole: |text| text.strip_suffix(';').and_then(|text| second_copy(text, '\n')).into_iter().collect(),
    without_end: |text| second_copy(text.trim_end(), '\n').unwrap_or_else(|| without_copy(text)),
    has_end_mark: true,
};

const CATEGORIES: &[&str] = &["|statement|", "|batch|"];

fn after_columns(text: &str) -> Option<&str> {
    let (before, mut rest) = CATEGORIES.iter().find_map(|category| text.split_once(category))?;
    let has_time = before.rsplit('|').next().is_some_and(|time| time.parse::<u64>().is_ok());
    // Old versions do not have these columns.
    for column in ["connection ", "url "] {
        if rest.starts_with(column) {
            rest = rest.split_once('|')?.1;
        }
    }
    has_time.then_some(rest)
}

fn after_header(text: &str) -> Option<&str> {
    let (_, header) = text.split_once("| took ")?;
    (header.contains("ms | statement | ") || header.contains("ms | batch | ")).then_some("")
}

/// The mark between the two copies can be in the statement too, as in `a || b`.
fn second_copy(text: &str, mark: char) -> Option<Statement> {
    let mut copies = text.match_indices(mark).map(|(at, _)| (&text[..at], &text[at + 1..]));
    let (_, filled) = copies.find(|(copy, filled)| has_same_text(copy.trim(), filled.trim()))?;
    (!needs_more(filled)).then(|| Statement::new(filled, Values::InPlace))
}

fn without_copy(sql: &str) -> Statement {
    Statement::in_place(sql).with_doubt(Some(Doubt::Interrupted))
}
