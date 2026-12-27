use super::server::ServerEntry;

/// The `csvlog` of PostgreSQL. A text with line breaks takes several lines, and the marks of a text are doubled in it.
#[derive(Default)]
pub struct Csv {
    unfinished: String,
    /// The last line ended inside a text.
    is_quoted: bool,
}

/// The columns that matter here, counted from 0. The documentation of PostgreSQL has the whole list.
const PROCESS: usize = 3;
const SEVERITY: usize = 11;
const MESSAGE: usize = 13;
const DETAIL: usize = 14;
const CONTEXT: usize = 18;
const STATEMENT: usize = 19;

impl Csv {
    /// Returns the lines of an entry when it has all of it, and any other line as it is.
    pub fn read(&mut self, raw: &str) -> Vec<String> {
        let mut lines = Vec::new();
        if is_start(raw) {
            lines = self.finish();
        } else if self.unfinished.is_empty() {
            return vec![exported_message(raw).unwrap_or_else(|| raw.to_string())];
        }
        self.unfinished.push_str(raw);
        self.is_quoted ^= raw.matches('"').count() % 2 == 1;
        if !self.is_quoted {
            let text = std::mem::take(&mut self.unfinished);
            lines.extend(entry_lines(&text).unwrap_or_else(|| raw_lines(&text)));
        }
        lines
    }

    pub fn finish(&mut self) -> Vec<String> {
        self.is_quoted = false;
        raw_lines(&std::mem::take(&mut self.unfinished))
    }
}

/// The message of `"2024-05-09T05:51:55","web","select ""id"" from t"`, as a service that keeps logs exports it.
fn exported_message(raw: &str) -> Option<String> {
    let text = raw.trim_end();
    let is_row = text.starts_with('"') && text.ends_with('"') && text.contains("\",\"") && !text.contains("\\\"");
    let message = columns(text).into_iter().find(|column| column.contains('"')).filter(|_| is_row)?;
    Some(message + "\n")
}

/// `2024-05-09 05:51:55.377 UTC,"user","database",23047,`
fn is_start(raw: &str) -> bool {
    let Some((time, rest)) = raw.split_once(',') else {
        return false;
    };
    let has_date = time.len() > 19 && time.as_bytes()[4] == b'-' && time.as_bytes()[10] == b' ';
    has_date && !time.contains(['"', '[', '=']) && rest.starts_with(['"', ','])
}

fn raw_lines(text: &str) -> Vec<String> {
    text.split_inclusive('\n').map(str::to_string).collect()
}

fn entry_lines(text: &str) -> Option<Vec<String>> {
    let columns = columns(text);
    let column = |index: usize| columns.get(index).map(String::as_str);
    let severity = column(SEVERITY)?;
    let is_severity =
        severity.len() > 2 && severity.chars().all(|letter| letter.is_ascii_uppercase() || letter.is_ascii_digit());
    let entry = ServerEntry {
        process: column(PROCESS)?,
        severity,
        message: column(MESSAGE)?,
        detail: column(DETAIL).unwrap_or_default(),
        context: column(CONTEXT).unwrap_or_default(),
        statement: column(STATEMENT).unwrap_or_default(),
    };
    is_severity.then(|| entry.lines())
}

fn columns(text: &str) -> Vec<String> {
    let mut columns = vec![String::new()];
    let mut is_quoted = false;
    let mut letters = text.trim_end_matches(['\n', '\r']).chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '"' if is_quoted && letters.peek() == Some(&'"') => {
                letters.next();
                columns.last_mut().unwrap().push('"');
            }
            '"' => is_quoted = !is_quoted,
            ',' if !is_quoted => columns.push(String::new()),
            letter => columns.last_mut().unwrap().push(letter),
        }
    }
    columns
}
