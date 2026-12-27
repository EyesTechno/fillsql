use super::marked::Format;
use crate::literal::{self, Node};
use crate::sql::has_percent_place;
use crate::value::{Doubt, Statement, Values};

/// `(0.001) SELECT ... WHERE "id" = 42; args=(42,); alias=default`: the values are already in the statement.
pub const DJANGO: Format =
    Format { after_mark, whole: |text| whole(text).into_iter().collect(), without_end, has_end_mark: true };

const DECIMALS_OF_TIME: usize = 3;

fn after_mark(text: &str) -> Option<&str> {
    text.match_indices('(').find_map(|(at, _)| {
        let (time, sql) = text[at + 1..].split_once(") ")?;
        let (seconds, decimals) = time.split_once('.')?;
        let is_time = decimals.len() == DECIMALS_OF_TIME && [seconds, decimals].iter().all(|part| is_digits(part));
        is_time.then_some(sql)
    })
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn whole(text: &str) -> Option<Statement> {
    let (sql, args) = text.rsplit_once("; args=")?;
    // With `executemany`, or with too many values, Django writes the statement as it was.
    if has_percent_place(sql) {
        return Some(Statement::new(sql, Values::Ordered(Vec::new())));
    }
    let doubt = has_text_without_quotes(sql, args).then_some(Doubt::Unquoted);
    Some(Statement::new(sql, Values::InPlace).with_doubt(doubt))
}

/// With SQL Server, or before Django 1.9, the log has `WHERE "id" = Ann; args=('Ann',)`.
fn has_text_without_quotes(sql: &str, args: &str) -> bool {
    let Some((Node::Tuple(args) | Node::List(args), _)) = literal::read(args) else {
        return false;
    };
    args.iter().any(|arg| match arg {
        Node::Text(text) => !text.is_empty() && sql.contains(text) && !sql.contains(&format!("'{text}'")),
        _ => false,
    })
}

fn without_end(sql: &str) -> Statement {
    Statement::in_place(sql).with_doubt(Some(Doubt::Interrupted))
}
