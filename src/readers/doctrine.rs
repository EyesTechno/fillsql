use super::marked::Format;
use crate::literal;
use crate::object::values_of;
use crate::value::{Doubt, Statement, Values};

/// The errors of Doctrine: `An exception occurred while executing 'SELECT ... WHERE id = ?' with params [42]:`
pub const DOCTRINE_ERROR: Format =
    Format { after_mark, whole: |text| whole(text).into_iter().collect(), without_end, has_end_mark: true };

const VALUES_MARK: &str = "' with params ";

fn after_mark(text: &str) -> Option<&str> {
    text.split_once("An exception occurred while executing '").map(|(_, sql)| sql)
}

fn whole(text: &str) -> Option<Statement> {
    let Some((sql, after)) = text.split_once(VALUES_MARK) else {
        let sql = text.trim_end().strip_suffix("':")?;
        return Some(Statement::new(sql, Values::Ordered(Vec::new())));
    };
    let (values, rest) = literal::read(after)?;
    let source = &after[..after.len() - rest.len()];
    // JSON has no line breaks inside a text, so a terminal has cut the line. And `"\x1f"`, for bytes, is not JSON.
    let is_readable = !source.contains('\n') && !source.contains("\"\\x");
    let values = if is_readable { values_of(values)? } else { Values::Ordered(Vec::new()) };
    Some(Statement::new(sql, values))
}

fn without_end(text: &str) -> Statement {
    let sql = text.split_once(VALUES_MARK).map_or(text, |(sql, _)| sql);
    Statement::without_values(sql).with_doubt(Some(Doubt::Interrupted))
}
