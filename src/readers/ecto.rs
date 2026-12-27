use super::marked::Format;
use crate::literal::{read_all, Node};
use crate::sql::{count_places, looks_like_sql, quoted_length, split};
use crate::value::{Doubt, Statement, Value, Values};

/// The statement is below the mark, and always ends in its values, as Elixir writes them:
/// ```text
/// [debug] QUERY OK source="users" db=0.4ms idle=1774.0ms
/// SELECT u0."id" FROM "users" AS u0 WHERE (u0."name" = $1) AND (u0."born" < $2) ["Ann", ~D[1990-05-24]]
/// ```
pub const ECTO: Format =
    Format { after_mark, whole: |text| whole(text).into_iter().collect(), without_end, has_end_mark: true };

const MARKS: &[&str] = &["QUERY OK", "QUERY ERROR"];
const TIME: &str = " db=";
const VALUES_START: &str = " [";
/// How a value can start. The name of a column of SQL Server, `[id]`, starts in another way.
const VALUE_STARTS: &[&str] = &["\"", "#", "%", "~", "<<", "[", "nil,", "true,", "false,"];

fn after_mark(text: &str) -> Option<&str> {
    let after = MARKS.iter().find_map(|mark| Some(text.split_once(mark)?.1))?;
    after.contains(TIME).then(|| &text[text.len()..])
}

fn whole(text: &str) -> Option<Statement> {
    // `begin []`
    if !looks_like_sql(text) {
        return None;
    }
    starts_of_values(text).find_map(|at| {
        let Node::List(nodes) = read_all(&text[at..])? else {
            return None;
        };
        Some(Statement::new(&text[..at], Values::Ordered(nodes.into_iter().map(value_of).collect())))
    })
}

/// Some values are not written in a way that can be read, such as `#Inspect.Error<...`, and take several lines.
fn without_end(text: &str) -> Statement {
    let is_value = |text: &str| {
        text.starts_with(|letter: char| letter.is_ascii_digit())
            || VALUE_STARTS.iter().any(|start| text.starts_with(start))
    };
    let Some(at) = starts_of_values(text).find(|at| is_value(&text[at + VALUES_START.len()..])) else {
        return Statement::without_values(text).with_doubt(Some(Doubt::Interrupted));
    };
    let sql = &text[..at];
    let places = count_places(&split(sql, &Values::Ordered(Vec::new())));
    Statement::new(sql, Values::Ordered(vec![Value::Missing; places]))
}

/// Where there is a ` [` that is not in a text or in a name.
fn starts_of_values(text: &str) -> impl Iterator<Item = usize> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        while at < text.len() {
            let rest = &text[at..];
            let is_start = rest.starts_with(VALUES_START);
            let start = at;
            at += quoted_length(rest).unwrap_or_else(|| rest.chars().next().map_or(1, char::len_utf8));
            if is_start {
                return Some(start);
            }
        }
        None
    })
}

fn value_of(node: Node) -> Value {
    match node {
        Node::Bare(text) => elixir_value(&text).unwrap_or_else(|| Node::Bare(text).into_value()),
        Node::List(nodes) => Value::list(nodes.into_iter().map(value_of).collect()),
        node => node.into_value(),
    }
}

/// `~U[2025-11-14 13:15:37Z]`, `Decimal.new("1.50")` or `<<131, 97>>`
fn elixir_value(text: &str) -> Option<Value> {
    if let Some(sigil) = text.strip_prefix('~') {
        let date = sigil.strip_prefix(['U', 'N', 'D', 'T'])?.strip_prefix('[')?.strip_suffix(']')?;
        return Some(Value::Text(date.to_string()));
    }
    if let Some(number) = text.strip_prefix("Decimal.new(\"") {
        return Some(Value::guess(number.strip_suffix("\")")?));
    }
    let bytes = text.strip_prefix("<<")?.strip_suffix(">>")?;
    let bytes: Option<Vec<u8>> = bytes.split(',').map(|byte| byte.trim().parse().ok()).collect();
    bytes.map(Value::Bytes)
}
