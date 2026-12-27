use crate::entries::{Entries, Entry};
use crate::fill::{fill, Dialect};
use crate::programs::Programs;
use crate::value::Statement;

/// Turns the lines of a log into statements that can run.
pub struct Log {
    entries: Entries,
    programs: Programs,
    dialect: Dialect,
}

impl Log {
    pub fn new(dialect: Dialect) -> Log {
        Log { entries: Entries::default(), programs: Programs::default(), dialect }
    }

    /// Reads one line, with its end, and returns the statements whose values are known with it.
    pub fn read(&mut self, raw: &str) -> Vec<String> {
        let entries = self.entries.read(raw);
        self.fill_entries(entries)
    }

    /// Returns the statements that were waiting for more lines.
    pub fn finish(&mut self) -> Vec<String> {
        let entries = self.entries.finish();
        let mut filled = self.fill_entries(entries);
        let statements = self.programs.finish();
        filled.extend(self.fill_all(&statements));
        filled
    }

    fn fill_entries(&mut self, entries: Vec<Entry>) -> Vec<String> {
        let mut statements = Vec::new();
        for entry in entries {
            statements.extend(match entry {
                Entry::Line(line) => self.programs.read(&line),
                Entry::Statement { program, statement } => self.programs.add(&program, statement),
            });
        }
        self.fill_all(&statements)
    }

    fn fill_all(&self, statements: &[Statement]) -> Vec<String> {
        statements.iter().map(|statement| fill(statement, self.dialect)).collect()
    }
}
