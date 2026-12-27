use super::server::ServerEntry;
use super::Entry;
use crate::line::Line;
use crate::literal::{self, Node};
use crate::object::statement_of;
use crate::sql::{looks_like_sql, starts_with_inner_word};

pub enum Unpacked {
    Entries(Vec<Entry>),
    /// What a program wrote, inside the JSON of Docker.
    Docker(String),
}

type Pairs = Vec<(Node, Node)>;

const MESSAGE_KEYS: &[&str] = &["message", "msg", "Message", "@m", "textPayload", "event"];
const LEVEL_KEYS: &[&str] = &["level", "LogLevel", "levelname", "severity", "@l", "log.level"];
const THREAD_KEYS: &[&str] = &["thread_name", "thread", "threadName", "process.thread.name"];
const LOGGER_KEYS: &[&str] =
    &["logger_name", "logger", "loggerName", "log.logger", "name", "Category", "SourceContext"];
const ERROR_KEYS: &[&str] = &["err", "error", "exception"];
const STATEMENT_KEYS: &[&str] = &["sql", "query"];

/// Takes the message out of one line of JSON: `{"level":"DEBUG","logger_name":"org.hibernate.SQL","message":"select 1"}`.
pub fn unpack(json: &Line) -> Option<Unpacked> {
    let Node::Map(pairs, _) = literal::read_all(&json.text)? else {
        return None;
    };
    if let (Some(log), Some(_)) = (text_of(&pairs, &["log"]), text_of(&pairs, &["stream"])) {
        return Some(Unpacked::Docker(log.to_string()));
    }
    let program = &json.program;
    if let Some(lines) = server_lines(&pairs) {
        let lines = lines.iter().map(|line| Line::new(line)).collect();
        return Some(Unpacked::Entries(entries_of(program, lines)));
    }
    if let Some(statement) = statement_of(&pairs, STATEMENT_KEYS).or_else(|| statement_inside(&pairs)) {
        return Some(Unpacked::Entries(vec![Entry::Statement { program: program.clone(), statement }]));
    }
    let messages: Vec<String> = message_of(&pairs).into_iter().chain(error_of(&pairs)).collect();
    if messages.is_empty() {
        return None;
    }
    let lines = messages.iter().flat_map(|message| message_lines(&pairs, message)).collect();
    Some(Unpacked::Entries(entries_of(program, lines)))
}

/// Takes the message out of an object with each key in its own line: `"sql": "Executing (default): SELECT \"id\" ..."`.
/// If the text is only a statement, the reader of objects needs the line as it is, to find its values.
pub fn unpack_field(line: &Line) -> Option<Vec<Entry>> {
    let (key, value) = line.text.split_once(": ").filter(|(_, value)| value.contains('\\'))?;
    let key = key.trim().trim_matches('"');
    if !MESSAGE_KEYS.contains(&key) && !STATEMENT_KEYS.contains(&key) {
        return None;
    }
    let (Node::Text(message), rest) = literal::read(value)? else {
        return None;
    };
    let is_whole = matches!(rest.trim(), "" | ",");
    (is_whole && !looks_like_sql(&message)).then(|| entries_of(&line.program, message_lines(&Vec::new(), &message)))
}

fn entries_of(program: &str, lines: Vec<Line>) -> Vec<Entry> {
    lines.into_iter().map(|line| Entry::Line(Line { program: program.to_string(), ..line })).collect()
}

/// Docker cuts a line of more than 16 KB in several objects, and only the last one has the line break.
#[derive(Default)]
pub struct Docker {
    unfinished: String,
}

impl Docker {
    pub fn read(&mut self, raw: &str) -> Vec<String> {
        self.unfinished.push_str(raw);
        if raw.ends_with('\n') {
            self.finish()
        } else {
            Vec::new()
        }
    }

    pub fn finish(&mut self) -> Vec<String> {
        let text = std::mem::take(&mut self.unfinished);
        text.split_inclusive('\n').map(str::to_string).collect()
    }
}

fn value_of<'a>(pairs: &'a Pairs, keys: &[&str]) -> Option<&'a Node> {
    let is_key = |node: &Node, key: &str| matches!(node, Node::Text(text) | Node::Bare(text) if text == key);
    keys.iter().find_map(|key| pairs.iter().find(|(name, _)| is_key(name, key))).map(|(_, value)| value)
}

fn text_of<'a>(pairs: &'a Pairs, keys: &[&str]) -> Option<&'a str> {
    match value_of(pairs, keys)? {
        Node::Text(text) | Node::Bare(text) => Some(text),
        _ => None,
    }
}

/// The `jsonlog` of PostgreSQL, alone or as the `record` of CloudNativePG.
fn server_lines(pairs: &Pairs) -> Option<Vec<String>> {
    let pairs = if let Some(Node::Map(record, _)) = value_of(pairs, &["record"]) { record } else { pairs };
    let entry = ServerEntry {
        process: text_of(pairs, &["pid", "process_id"])?,
        severity: text_of(pairs, &["error_severity"])?,
        message: text_of(pairs, &["message"])?,
        detail: text_of(pairs, &["detail"]).unwrap_or_default(),
        context: text_of(pairs, &["context"]).unwrap_or_default(),
        statement: text_of(pairs, &["statement", "query"]).unwrap_or_default(),
    };
    Some(entry.lines())
}

/// `{"module":"pgx","pgx":{"sql":"select 1","args":[]},"message":"Query"}`
fn statement_inside(pairs: &Pairs) -> Option<crate::value::Statement> {
    let objects =
        pairs.iter().filter_map(|(_, value)| if let Node::Map(pairs, _) = value { Some(pairs) } else { None });
    objects.filter_map(|pairs| statement_of(pairs, STATEMENT_KEYS)).next()
}

fn message_of(pairs: &Pairs) -> Option<String> {
    if let Some(message) = text_of(pairs, MESSAGE_KEYS) {
        return Some(message.to_string());
    }
    // Serilog can write only the template: `{"@mt":"Executed DbCommand ({elapsed}ms) ...","elapsed":"3"}`.
    let template = text_of(pairs, &["@mt"])?;
    let mut message = template.to_string();
    for (name, value) in pairs {
        if let (Node::Text(name), Node::Text(value) | Node::Bare(value)) = (name, value) {
            message = message.replace(&format!("{{{name}}}"), value);
        }
    }
    Some(message)
}

/// `{"msg":"request failed","err":{"message":"Failed query: ..."}}`
fn error_of(pairs: &Pairs) -> Option<String> {
    match value_of(pairs, ERROR_KEYS)? {
        Node::Map(error, _) => text_of(error, MESSAGE_KEYS),
        Node::Text(error) => Some(error.as_str()),
        _ => None,
    }
    .map(str::to_string)
}

/// The lines that a plain log would have. The time is never used, but it tells that an entry starts.
fn message_lines(pairs: &Pairs, message: &str) -> Vec<Line> {
    let thread = text_of(pairs, THREAD_KEYS).map(|thread| format!("[{thread}] ")).unwrap_or_default();
    let level = text_of(pairs, LEVEL_KEYS).unwrap_or("INFO").to_uppercase();
    let logger = text_of(pairs, LOGGER_KEYS).unwrap_or_default();
    // A program that collects lines can have put one half of a statement in each object.
    let header =
        if starts_with_inner_word(message) { String::new() } else { format!("00:00:00 {level} {thread}{logger} : ") };
    let mut lines: Vec<Line> =
        format!("{header}{message}").split('\n').map(|line| Line::new(&format!("{line}\n"))).collect();
    if let Some(last) = lines.last_mut() {
        last.is_full |= Line::is_usual_limit(message.len());
    }
    lines
}
