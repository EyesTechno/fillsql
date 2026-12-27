use super::efcore::bytes_of;
use super::marked::Format;
use crate::line::without_groups;
use crate::sql::{quoted_length, word_length};
use crate::value::{is_number, Statement, Value, Values};

/// The values come after the last `;` of the statement:
/// ```text
/// NHibernate: SELECT * FROM Users WHERE Id = @p0;@p0 = 42 [Type: Int32 (0:0:0)]
/// DEBUG NHibernate.SQL - SELECT * FROM Users WHERE Name = :p0;:p0 = 'Ann' [Type: String (4000:0:0)]
/// ```
pub const NHIBERNATE: Format = Format {
    after_mark,
    whole: |text| whole(text).into_iter().collect(),
    without_end: |text| read(text).unwrap_or_else(|| statement(text, Vec::new())),
    has_end_mark: false,
};

const CONSOLE: &str = "NHibernate:";
const LOGGER: &str = "NHibernate.SQL";
/// `command 0:INSERT ...`, below `Batch commands:`
const BATCH: &str = "command ";

const TYPE_START: &str = " [Type: ";
const TYPE_END: &str = ")]";
const NUMBER_TYPES: &[&str] =
    &["Byte", "SByte", "Int16", "Int32", "Int64", "UInt16", "UInt32", "UInt64", "Decimal", "Double", "Single"];
const MOST_LETTERS: usize = 1000;
const CUT_END: &str = "...";

fn after_mark(text: &str) -> Option<&str> {
    if let Some((_, sql)) = text.split_once(CONSOLE) {
        return Some(sql);
    }
    if let Some((_, sql)) = text.split_once(LOGGER) {
        return Some(without_groups(sql));
    }
    let (number, sql) = text.trim_start().strip_prefix(BATCH)?.split_once(':')?;
    number.parse::<usize>().ok().map(|_| sql)
}

/// The statement, if the last of its values has its end.
fn whole(text: &str) -> Option<Statement> {
    read(text).filter(|_| text.trim_end().ends_with(TYPE_END))
}

fn read(text: &str) -> Option<Statement> {
    let at = start_of_values(text)?;
    let (sql, values) = text.split_at(at);
    let is_sql_server = sql.contains('[');
    // Only PostgreSQL has booleans of its own, and its places start with `:`.
    let has_booleans = values.trim_start().starts_with(':');
    let parameters = read_parameters(values.trim()).into_iter().map(|(name, value)| {
        let value = match value {
            Value::Bare(text) if !has_booleans && text == "TRUE" => Value::Bare("1".to_string()),
            Value::Bare(text) if !has_booleans && text == "FALSE" => Value::Bare("0".to_string()),
            Value::Bytes(bytes) if is_sql_server => Value::Bare(format!("0x{}", hexadecimal(&bytes))),
            value => value,
        };
        (name.to_string(), value)
    });
    Some(Statement { is_end_known: true, ..statement(sql, parameters.collect()) })
}

/// A place whose value is not in the log would look like a variable, so it needs to be known as missing.
fn statement(sql: &str, mut values: Vec<(String, Value)>) -> Statement {
    let names = (0..).map(|number| format!("p{number}")).take_while(|name| has_place(sql, name));
    for name in names {
        if !values.iter().any(|(known, _)| *known == name) {
            values.push((name, Value::Missing));
        }
    }
    Statement { values: Values::Named(values), ..Statement::without_values(sql) }
}

fn has_place(sql: &str, name: &str) -> bool {
    ['@', ':', '?'].iter().any(|mark| sql.contains(&format!("{mark}{name}")))
}

/// Where `@p0 = 42 [Type: ...` starts, after a `;` that is not in a text.
fn start_of_values(text: &str) -> Option<usize> {
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        if rest.strip_prefix(';').is_some_and(|after| parameter_start(after.trim_start()).is_some()) {
            return Some(at + 1);
        }
        at += quoted_length(rest).unwrap_or_else(|| rest.chars().next().map_or(1, char::len_utf8));
    }
    None
}

/// The name and what follows `@p0 = `.
fn parameter_start(text: &str) -> Option<(&str, &str)> {
    let name = text.strip_prefix(['@', ':', '?'])?;
    let (name, rest) = name.split_at(word_length(name));
    rest.strip_prefix(" = ").filter(|_| !name.is_empty()).map(|value| (name, value))
}

/// The quotes inside a value are not doubled, so it ends only where its type and then another parameter follow.
fn read_parameters(text: &str) -> Vec<(&str, Value)> {
    let mut parameters = Vec::new();
    let mut start = 0;
    for (at, separator) in text.match_indices(", ") {
        let next = at + separator.len();
        if text[start..at].ends_with(TYPE_END) && parameter_start(&text[next..]).is_some() {
            parameters.extend(read_parameter(&text[start..at]));
            start = next;
        }
    }
    parameters.extend(read_parameter(&text[start..]));
    parameters
}

fn read_parameter(text: &str) -> Option<(&str, Value)> {
    let (name, value) = parameter_start(text)?;
    let typed = value.strip_suffix(TYPE_END).and_then(|value| value.rsplit_once(TYPE_START));
    let value = typed
        .map_or(Value::Missing, |(value, kind)| typed_value(value, kind.split_whitespace().next().unwrap_or_default()));
    Some((name, value))
}

fn typed_value(text: &str, kind: &str) -> Value {
    if let Some(inside) = text.strip_prefix('\'').and_then(|text| text.strip_suffix('\'')) {
        let is_cut = inside.ends_with(CUT_END) && inside.chars().count() == MOST_LETTERS + CUT_END.len();
        return if is_cut { Value::Missing } else { Value::Text(inside.to_string()) };
    }
    match text {
        "NULL" => Value::Null,
        "True" | "False" if kind == "Boolean" => Value::boolean(text == "True"),
        _ if NUMBER_TYPES.contains(&kind) && is_number(text) => Value::Bare(text.to_string()),
        // In some languages the number has a comma: `1,5`.
        _ if NUMBER_TYPES.contains(&kind) => Value::Missing,
        _ if kind == "Binary" => text.strip_prefix("0x").and_then(bytes_of).map_or(Value::Missing, Value::Bytes),
        _ if text.starts_with(|first: char| first.is_ascii_hexdigit()) => Value::Text(text.to_string()),
        _ => Value::Missing,
    }
}

fn hexadecimal(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}
