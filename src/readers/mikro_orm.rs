use super::marked::Format;
use crate::sql::{count_places, split};
use crate::value::{Statement, Values};

/// `[query] select * from "user" where "id" = 42 [took 2 ms, 1 result]`. The values are in the statement, unless only
/// `query` is on in the settings: then there are places without values.
pub const MIKRO_ORM: Format = Format {
    after_mark,
    whole: |text| whole(text).into_iter().collect(),
    without_end: |sql| Statement { is_end_known: false, ..statement(sql) },
    has_end_mark: false,
};

const MARK: &str = "[query] ";
const TIME_TAKEN: &str = " [took ";

fn after_mark(text: &str) -> Option<&str> {
    let (before, sql) = text.split_once(MARK)?;
    (before.is_empty() || before.ends_with(char::is_whitespace)).then_some(sql)
}

fn whole(text: &str) -> Option<Statement> {
    text.rsplit_once(TIME_TAKEN).map(|(sql, _)| statement(sql))
}

fn statement(sql: &str) -> Statement {
    let places = count_places(&split(sql, &Values::Ordered(Vec::new())));
    let values = if places > 0 { Values::Ordered(Vec::new()) } else { Values::InPlace };
    Statement::new(sql, values)
}
