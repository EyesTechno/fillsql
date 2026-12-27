use super::debug_time::without_debug_time;
use super::marked::Format;
use crate::literal::{self, Node};
use crate::sql::{count_places, split};
use crate::value::{Statement, Values};

/// `Executing (default): SELECT ... WHERE id = $1; 42, "Ann"`: the values are JSON, and only there with
/// `logQueryParameters`. Without places, they are in the statement.
pub const SEQUELIZE: Format = Format {
    after_mark,
    whole: |text| whole(text).into_iter().collect(),
    without_end: |text| Statement::without_values(without_time(text)),
    has_end_mark: false,
};

/// With `DEBUG=sequelize:*`, each statement is there twice: before and after it runs.
const DEBUG_NAME: &str = "sequelize:";

fn after_mark(text: &str) -> Option<&str> {
    let (before, rest) = text.split_once("Executing (").or_else(|| {
        let after_running = text.split_once("Executed (");
        after_running.filter(|(before, _)| !before.contains(DEBUG_NAME))
    })?;
    let (connection, sql) = rest.split_once("): ")?;
    let is_connection = !connection.contains(char::is_whitespace);
    let has_only_a_name = !before.ends_with(char::is_alphanumeric);
    (is_connection && has_only_a_name).then_some(without_options(sql))
}

/// Some loggers print the options of the query too: `SELECT 1; { plain: false,`. The values are JSON, with quotes around
/// each name.
fn without_options(text: &str) -> &str {
    let is_name = |name: &str| !name.is_empty() && name.chars().all(|letter| letter.is_ascii_alphabetic());
    let starts_options = |rest: &str| rest.split_once(": ").is_some_and(|(name, _)| is_name(name));
    let is_in_text = |at: usize| text[..at].matches('\'').count() % 2 == 1;
    let mut starts = text.match_indices(" { ");
    let start = starts.find(|(at, brace)| !is_in_text(*at) && starts_options(&text[at + brace.len()..]));
    start.map_or(text, |(at, _)| &text[..at])
}

fn whole(text: &str) -> Option<Statement> {
    let text = without_time(text);
    text.match_indices("; ").find_map(|(at, _)| {
        let Node::List(nodes) = literal::read_all(&format!("[{}]", &text[at + 2..]))? else {
            return None;
        };
        if nodes.is_empty() || !nodes.iter().all(is_json) {
            return None;
        }
        let sql = &text[..at];
        let values = Values::Ordered(nodes.into_iter().map(Node::into_value).collect());
        Some(Statement::new(sql, values)).filter(|statement| count_places(&split(sql, &statement.values)) > 0)
    })
}

/// `SELECT 1; SELECT 2` has a second statement, not a value.
fn is_json(node: &Node) -> bool {
    match node {
        Node::Bare(word) => literal::is_plain(word),
        _ => true,
    }
}

/// `debug` ends its lines with `+3ms`, and the option `benchmark` with `Elapsed time: 3ms`.
fn without_time(text: &str) -> &str {
    let text = without_debug_time(text);
    let is_time = |word: &str| word.trim_end_matches(char::is_alphabetic).parse::<u32>().is_ok();
    text.rsplit_once(" Elapsed time: ").filter(|(_, time)| is_time(time)).map_or(text, |(sql, _)| sql)
}
