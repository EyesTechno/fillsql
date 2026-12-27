use crate::line::Line;

/// The server of PostgreSQL gives each line of an entry to syslog alone, and also cuts the lines of more than 900 bytes
/// at a space. The two numbers are the entry and its part:
/// ```text
/// May 17 14:26:16 host postgres[792]: [21-1] LOG:  statement: SELECT a
/// May 17 14:26:16 host postgres[792]: [21-2] #011FROM t
/// ```
#[derive(Default)]
pub struct Syslog {
    /// One for each process, because their lines can be mixed.
    entries: Vec<Entry>,
}

struct Entry {
    process: String,
    number: u64,
    last_part: u64,
    lines: Vec<Line>,
    last_length: usize,
}

struct Part<'a> {
    process: &'a str,
    number: u64,
    part: u64,
    text: &'a str,
}

/// The longest part. If it has no spaces, it is cut anywhere, but not inside a letter of up to four bytes.
const LONGEST_PART: usize = 900;
const SHORTEST_FULL_PART: usize = LONGEST_PART - 3;

/// How syslog writes a tab, which is what the server puts before each line that goes on.
const TAB: &str = "#011";

impl Syslog {
    pub fn read(&mut self, line: Line) -> Vec<Line> {
        let Some(part) = part_of(&line.text) else {
            return vec![line];
        };
        let at = self.entries.iter().position(|entry| entry.process == part.process);
        if let Some(entry) = at.map(|at| &mut self.entries[at]).filter(|entry| entry.number == part.number) {
            entry.add(&part, &line);
            return Vec::new();
        }
        let finished = at.map(|at| self.entries.remove(at).lines).unwrap_or_default();
        let (process, number, last_part, last_length) =
            (part.process.to_string(), part.number, part.part, part.text.len());
        self.entries.push(Entry { process, number, last_part, last_length, lines: vec![line] });
        finished
    }

    pub fn finish(&mut self) -> Vec<Line> {
        self.entries.drain(..).flat_map(|entry| entry.lines).collect()
    }
}

impl Entry {
    fn add(&mut self, part: &Part, line: &Line) {
        let was_full = self.last_length >= SHORTEST_FULL_PART;
        let is_next = part.part == self.last_part + 1;
        self.last_part = part.part;
        self.last_length = part.text.len();
        let next_line = part.text.strip_prefix(TAB).or_else(|| part.text.strip_prefix('\t'));
        let Some(last) = self.lines.last_mut() else {
            return;
        };
        // If syslog has lost a part, the line before it has no end.
        last.has_end &= is_next;
        let new_line = |text: String| Line { program: line.program.clone(), ..Line::new(&text) };
        match next_line {
            Some(text) => self.lines.push(new_line(format!("\t{text}\n"))),
            None if part.text.starts_with(' ') || was_full => last.text.push_str(part.text),
            None => self.lines.push(new_line(format!("{}\n", line.text))),
        }
    }
}

fn part_of(text: &str) -> Option<Part<'_>> {
    let (_, rest) = text.split_once("postgres[")?;
    let (process, rest) = rest.split_once("]: [")?;
    let (numbers, text) = rest.split_once("] ")?;
    let (number, part) = numbers.split_once('-')?;
    Some(Part { process, number: number.parse().ok()?, part: part.parse().ok()?, text })
}
