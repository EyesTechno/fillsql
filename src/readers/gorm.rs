use super::marked::Format;
use crate::value::Statement;

/// `[0.269ms] [rows:1] SELECT * FROM users WHERE id = 42`: the values are already in the statement, unless its logger
/// has `ParameterizedQueries`.
pub const GORM: Format = Format { after_mark, whole: |_| Vec::new(), without_end, has_end_mark: false };

fn after_mark(text: &str) -> Option<&str> {
    let (time, rest) = text.split_once("[rows:")?;
    // The statement can start in the next line, and an editor can have taken out the space at the end of this one.
    let (_, sql) = rest.split_once("] ").or_else(|| rest.strip_suffix(']').map(|rows| (rows, "")))?;
    time.trim_end().ends_with("ms]").then_some(sql)
}

/// GORM writes `'<binary>'` in place of bytes. As a place without a value, it gets a comment.
fn without_end(sql: &str) -> Statement {
    Statement::without_values(&sql.replace("'<binary>'", "?").replace("\"<binary>\"", "?"))
}
