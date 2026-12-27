//! Some logs have each entry inside another format: JSON, CSV, or the lines of syslog. This takes them out, so that the
//! readers see the same lines as in a plain log.

use crate::line::Line;
use crate::value::Statement;

mod csv;
mod json;
mod server;
mod syslog;

pub enum Entry {
    Line(Line),
    /// A JSON object can have the statement in one key and its values in another.
    Statement {
        program: String,
        statement: Statement,
    },
}

#[derive(Default)]
pub struct Entries {
    csv: csv::Csv,
    syslog: syslog::Syslog,
    docker: json::Docker,
}

impl Entries {
    pub fn read(&mut self, raw: &str) -> Vec<Entry> {
        self.csv.read(raw).into_iter().flat_map(|raw| self.read_line(&raw)).collect()
    }

    pub fn finish(&mut self) -> Vec<Entry> {
        let mut entries: Vec<Entry> = self.csv.finish().into_iter().flat_map(|raw| self.read_line(&raw)).collect();
        entries.extend(self.docker.finish().into_iter().flat_map(|raw| self.read_line(&raw)).collect::<Vec<_>>());
        entries.extend(self.syslog.finish().into_iter().map(Entry::Line));
        entries
    }

    fn read_line(&mut self, raw: &str) -> Vec<Entry> {
        let line = Line::new(raw);
        if !line.text.trim_start().starts_with('{') {
            if let Some(entries) = json::unpack_field(&line) {
                return entries;
            }
            return self.syslog.read(line).into_iter().map(Entry::Line).collect();
        }
        match json::unpack(&line) {
            Some(json::Unpacked::Entries(entries)) => entries,
            Some(json::Unpacked::Docker(raw)) => {
                self.docker.read(&raw).into_iter().flat_map(|raw| self.read_line(&raw)).collect()
            }
            None => vec![Entry::Line(line)],
        }
    }
}
