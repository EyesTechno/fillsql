use crate::fill::Dialect;

pub const HELP: &str = "\
Turns the SQL in your logs into SQL that you can run.

  fillsql app.log
  npm start | fillsql
  pbpaste | fillsql

It finds the statements with ?, $1, :name or @p0 and the values that the log has for them, and
prints the statements with the values in their place. It never runs them.

It reads the logs of Hibernate, EclipseLink, Spring JDBC, MyBatis, SQLAlchemy, Rails, TypeORM,
Drizzle, Prisma, Sequelize, Knex, MikroORM, Entity Framework Core, NHibernate, Doctrine, Laravel,
Django, peewee, Ecto, GORM, pgx, sqlx, jOOQ, P6Spy, datasource-proxy and PostgreSQL, without being
told which one, also inside JSON or syslog.

Options:
  --mysql        write \\ in texts as \\\\, as MySQL and MariaDB need. Without it, only statements
                 with `names` in backticks get this
  -h, --help     show this help
  -V, --version  show the version
";

pub struct Options {
    pub files: Vec<String>,
    pub dialect: Dialect,
}

pub enum Action {
    Help,
    Version,
    Fill(Options),
}

pub fn parse(arguments: impl Iterator<Item = String>) -> Result<Action, String> {
    let mut options = Options { files: Vec::new(), dialect: Dialect::Unknown };
    for argument in arguments {
        match argument.as_str() {
            "-h" | "--help" => return Ok(Action::Help),
            "-V" | "--version" => return Ok(Action::Version),
            "--mysql" => options.dialect = Dialect::MySql,
            unknown if unknown.starts_with('-') => return Err(format!("unknown option {unknown}, see fillsql --help")),
            file => options.files.push(file.to_string()),
        }
    }
    Ok(Action::Fill(options))
}
