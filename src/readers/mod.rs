//! One reader for each kind of log. All of them see every line, and each one knows its own.

use crate::line::Line;
use crate::sql::is_message;
use crate::value::{Doubt, Statement};

mod bound;
mod datasource_proxy;
mod debug_time;
mod django;
mod doctrine;
mod eclipselink;
mod ecto;
mod efcore;
mod gorm;
mod hibernate;
mod jooq;
mod knex;
mod laravel_error;
mod logfmt;
mod marked;
mod mikro_orm;
mod monolog;
mod mybatis;
mod nhibernate;
mod p6spy;
mod params;
mod peewee;
mod postgres;
mod query_log;
mod rails;
mod sequelize;
mod spring_jdbc;
mod sqlalchemy;
mod waiting;

use marked::Marked;
use waiting::Waiting;

/// The bytes of a statement or of a value that takes several lines. One whose end is not in the log would take all the
/// lines after it, and each line makes it be read again.
const LONGEST_TEXT: usize = 200_000;

pub trait Reader {
    /// Reads one line and returns the statements that are complete with it.
    fn read(&mut self, line: &Line) -> Vec<Statement>;

    /// Returns what was waiting for more lines when the log ends.
    fn finish(&mut self) -> Vec<Statement>;

    /// Is the last line part of a statement that can go on in the next one?
    fn is_in_statement(&self) -> bool;

    /// The statements that are not finished yet could have lost a part.
    fn doubt(&mut self, doubt: Doubt);
}

pub struct Readers {
    readers: Vec<Box<dyn Reader>>,
    waiting: Waiting,
}

impl Readers {
    pub fn new() -> Readers {
        let readers: Vec<Box<dyn Reader>> = vec![
            Box::<hibernate::Hibernate>::default(),
            Box::<spring_jdbc::SpringJdbc>::default(),
            Box::<eclipselink::EclipseLink>::default(),
            Box::<mybatis::MyBatis>::default(),
            Box::<sqlalchemy::SqlAlchemy>::default(),
            Box::new(Marked::new(&rails::RAILS)),
            Box::new(Marked::new(&django::DJANGO)),
            Box::<peewee::Peewee>::default(),
            Box::new(Marked::new(&ecto::ECTO)),
            Box::new(Marked::new(&gorm::GORM)),
            Box::new(Marked::new(&monolog::MONOLOG)),
            Box::<monolog::MonologContext>::default(),
            Box::new(Marked::new(&doctrine::DOCTRINE_ERROR)),
            Box::<query_log::QueryLog>::default(),
            Box::new(Marked::new(&laravel_error::LARAVEL_ERROR)),
            Box::new(Marked::new(&datasource_proxy::DATASOURCE_PROXY)),
            Box::new(Marked::new(&p6spy::P6SPY)),
            Box::new(Marked::new(&p6spy::P6SPY_LINES)),
            Box::<jooq::Jooq>::default(),
            Box::<params::Params>::default(),
            Box::new(Marked::new(&sequelize::SEQUELIZE)),
            Box::<knex::Knex>::default(),
            Box::new(Marked::new(&mikro_orm::MIKRO_ORM)),
            Box::<logfmt::Logfmt>::default(),
            Box::<efcore::EfCore>::default(),
            Box::new(Marked::new(&nhibernate::NHIBERNATE)),
            Box::<postgres::Postgres>::default(),
        ];
        Readers { readers, waiting: Waiting::default() }
    }

    pub fn read(&mut self, line: &Line) -> Vec<Statement> {
        self.waiting.count_line();
        let statements = self.readers.iter_mut().flat_map(|reader| reader.read(line));
        for statement in statements.filter(|statement| !is_message(&statement.sql)) {
            self.waiting.add(statement);
        }
        let is_expected = self.readers.iter().any(|reader| reader.is_in_statement());
        if line.is_loose_sql() && !is_expected {
            self.doubt(Doubt::Interrupted, |_| true);
        }
        if line.is_full {
            self.doubt(Doubt::LongLine, |reader| reader.is_in_statement());
        }
        if !line.has_end {
            self.doubt(Doubt::LogCut, |reader| reader.is_in_statement());
        }
        self.waiting.take_ready()
    }

    /// Puts a statement that needs no reader in its place among the others.
    pub fn add(&mut self, statement: Statement) -> Vec<Statement> {
        self.waiting.add(statement);
        self.waiting.take_ready()
    }

    pub fn finish(&mut self) -> Vec<Statement> {
        let statements = self.readers.iter_mut().flat_map(|reader| reader.finish());
        for statement in statements.filter(|statement| !is_message(&statement.sql)) {
            self.waiting.add(statement);
        }
        self.waiting.take_all()
    }

    fn doubt(&mut self, doubt: Doubt, is_affected: impl Fn(&dyn Reader) -> bool) {
        for reader in self.readers.iter_mut().filter(|reader| is_affected(reader.as_ref())) {
            reader.doubt(doubt);
        }
        self.waiting.doubt(doubt);
    }
}
