//! One reader for each kind of log. All of them see every line, and each one knows its own.

use crate::line::Line;
use crate::value::Statement;

mod efcore;
mod hibernate;
mod mybatis;
mod params;
mod postgres;
mod rails;
mod sqlalchemy;

pub trait Reader {
    /// Reads one line and returns the statements that are complete with it.
    fn read(&mut self, line: &Line) -> Vec<Statement>;

    /// Returns what was waiting for more lines when the log ends.
    fn finish(&mut self) -> Vec<Statement>;
}

pub struct Readers(Vec<Box<dyn Reader>>);

impl Readers {
    pub fn new() -> Readers {
        Readers(vec![
            Box::<hibernate::Hibernate>::default(),
            Box::<mybatis::MyBatis>::default(),
            Box::<sqlalchemy::SqlAlchemy>::default(),
            Box::<rails::Rails>::default(),
            Box::<params::Params>::default(),
            Box::<efcore::EfCore>::default(),
            Box::<postgres::Postgres>::default(),
        ])
    }

    pub fn read(&mut self, line: &Line) -> Vec<Statement> {
        self.0.iter_mut().flat_map(|reader| reader.read(line)).collect()
    }

    pub fn finish(&mut self) -> Vec<Statement> {
        self.0.iter_mut().flat_map(|reader| reader.finish()).collect()
    }
}
