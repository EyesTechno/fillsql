//! Several programs can write in the same log. Each one has its own readers, so that the values of one are never
//! written in the statement of another.

use crate::line::Line;
use crate::readers::Readers;
use crate::value::Statement;

/// More programs than these do not write in one log. If there are more names, they are something else.
const MOST_PROGRAMS: usize = 100;

#[derive(Default)]
pub struct Programs {
    /// The name of each program and its readers, the oldest first.
    programs: Vec<(String, Readers)>,
    /// The program of the line before.
    last: String,
}

impl Programs {
    pub fn read(&mut self, line: &Line) -> Vec<Statement> {
        // The terminal can cut a long line in two, and the second one has no name.
        let is_rest_of_line = line.program.is_empty() && !line.starts_entry();
        if !is_rest_of_line {
            self.last.clone_from(&line.program);
        }
        let program = self.last.clone();
        let mut statements = self.make_room_for(&program);
        statements.extend(self.readers_of(&program).read(line));
        statements
    }

    /// Puts a statement that needs no reader in its place among the others of the program.
    pub fn add(&mut self, program: &str, statement: Statement) -> Vec<Statement> {
        let mut statements = self.make_room_for(program);
        statements.extend(self.readers_of(program).add(statement));
        statements
    }

    pub fn finish(&mut self) -> Vec<Statement> {
        self.programs.drain(..).flat_map(|(_, mut readers)| readers.finish()).collect()
    }

    fn make_room_for(&mut self, program: &str) -> Vec<Statement> {
        if self.programs.len() < MOST_PROGRAMS || self.position_of(program).is_some() {
            return Vec::new();
        }
        let (_, mut readers) = self.programs.remove(0);
        readers.finish()
    }

    fn readers_of(&mut self, program: &str) -> &mut Readers {
        let at = self.position_of(program).unwrap_or(self.programs.len());
        if at == self.programs.len() {
            self.programs.push((program.to_string(), Readers::new()));
        }
        &mut self.programs[at].1
    }

    fn position_of(&self, program: &str) -> Option<usize> {
        self.programs.iter().position(|(name, _)| name == program)
    }
}
