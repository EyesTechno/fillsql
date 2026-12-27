# fillsql

Turns the SQL in your logs into SQL that you can **run**.

This is what an application writes when you ask it to log its queries:

```console
$ cat app.log
18:36:00.987 DEBUG [exec-7] org.hibernate.SQL : select * from users where name=? and born<? limit ?
18:36:00.991  INFO [exec-2] c.e.api.Health    : ok
18:36:00.992 TRACE [exec-7] o.h.type.descriptor.sql.BasicBinder : binding parameter [1] as [VARCHAR] - [O'Brien]
18:36:00.992 TRACE [exec-7] o.h.type.descriptor.sql.BasicBinder : binding parameter [2] as [DATE] - [1990-05-24]
18:36:00.992 TRACE [exec-7] o.h.type.descriptor.sql.BasicBinder : binding parameter [3] as [INTEGER] - [10]
```

And this is what you want to paste into your database client:

```console
$ fillsql app.log
select * from users where name='O''Brien' and born<'1990-05-24' limit 10;
```

**[Try it in your browser](https://eyestechno.github.io/fillsql/)**: paste your log and copy the statements. The log does not leave your computer.

It works while the application runs too: `npm run dev | fillsql`. It only reads and prints: it never connects to a database.

## Install

[Download the program](https://github.com/EyesTechno/fillsql/releases/latest) for Linux, macOS or Windows and put it in a folder of your `PATH`. On Linux and macOS, this gets the right one:

```bash
case $(uname -sm) in
  'Darwin arm64') target=aarch64-apple-darwin ;;
  'Darwin x86_64') target=x86_64-apple-darwin ;;
  'Linux aarch64') target=aarch64-unknown-linux-musl ;;
  *) target=x86_64-unknown-linux-musl ;;
esac
curl -fsSL "https://github.com/EyesTechno/fillsql/releases/latest/download/fillsql-$target.tar.gz" | tar -xz
sudo mkdir -p /usr/local/bin && sudo install "fillsql-$target/fillsql" /usr/local/bin/
```

Or build it with [Rust](https://rustup.rs) 1.80 or later:

```bash
cargo install --git https://github.com/EyesTechno/fillsql
```

It is one program with no dependencies.

## Which logs it reads

You do not have to say which one it is, and one log can have several.

| Log | What it looks for |
| --- | --- |
| Hibernate 5 and 6, Spring Data JPA | `org.hibernate.SQL` or `Hibernate:`, and `binding parameter [1] as [BIGINT] - [42]` |
| EclipseLink | `[EL Fine]: sql: ...--Connection(2)--SELECT ... ?` and `bind => [42, Ann]` |
| Spring JDBC (`JdbcTemplate`), Spring Data JDBC | `Executing prepared SQL statement [select ... ?]` and `Setting SQL statement parameter value: column index 1, parameter value [42], ...` |
| MyBatis, MyBatis-Plus | `==>  Preparing: ...` and `==> Parameters: 42(Integer), Ann(String)` |
| SQLAlchemy | `sqlalchemy.engine.Engine ...` and `[generated in 0.0001s] (42, 'Ann')`, and the `[SQL: ...]` of its errors |
| Rails | `User Load (0.3ms)  SELECT ... $1  [["id", 42]]` |
| TypeORM | `query: SELECT ... $1 -- PARAMETERS: [42]` |
| Sequelize | `Executing (default): SELECT ... $1; 42, "Ann"` |
| Knex | the `sql` and `bindings` of its `query` event, printed as an object, and `knex:query` with `knex:bindings` |
| MikroORM | `[query] select ... where "id" = 42 [took 2 ms, 1 result]`, which has the values in the statement already |
| Drizzle | `Query: select ... $1 -- params: [42]`, and the `Failed query:` of its errors |
| Prisma | the `query` and `params` of its query event, printed as an object or as `Query: ...` and `Params: ...`, and `prisma:query SELECT ...`, which has no values |
| Entity Framework Core | `Executed DbCommand (3ms) [Parameters=[@p0='42'], ...` |
| NHibernate | `NHibernate: SELECT ... @p0;@p0 = 42 [Type: Int32 (0:0:0)]`, and the same after the name of its logger, `NHibernate.SQL` |
| Doctrine, Symfony | `doctrine.DEBUG: SELECT ... ? [42] []`, `Executing statement: ...` with its `{"sql":...,"params":...}`, and the `while executing '...' with params [42]` of its errors |
| Laravel | What `DB::getQueryLog()` gives, printed with `dd`, `dump`, `print_r`, `var_dump`, `var_export`, `Log::info` or as JSON, the `dd()` of a query, `local.INFO: select ... ? [42]`, which is what `Log::info` writes with a listener, also with names (`{"bindings":[42],"time":2.8}` or `{"sql":...,"bindings":...}`), and the errors, `(Connection: mysql, SQL: select ...)` |
| pgx (Go) | `args=[42,"Ann"] ... sql="select ... $1"` |
| sqlx (Rust) | `sqlx::query ... db.statement="SELECT ..."`, which has no values |
| Django | `(0.001) SELECT ... WHERE "id" = 42; args=(42,)`, which has the values in the statement already |
| peewee | `('SELECT ... ?', [42])` |
| Ecto (Elixir) | `QUERY OK source="users" db=0.4ms` and, in the next line, `SELECT ... $1 [42]` |
| GORM | `[0.269ms] [rows:1] SELECT ... WHERE id = 42`, which has them too |
| jOOQ | `Executing query : ...` and `-> with bind values : ...`, which has them too |
| datasource-proxy | `Query:["select ... ?"], Params:[(42,Ann)]` |
| P6Spy | `...\|statement\|connection 4\|url ...\|` and the statement twice, the second time with its values, and its `MultiLineFormat` |
| PostgreSQL server | `LOG:  execute <unnamed>: ...` and `DETAIL:  parameters: $1 = '42'`, and `LOG:  statement: ...`, which has its values. Also the `STATEMENT:` of the errors and the `Query Text:` of `auto_explain`, with their values if the log has them |

These logs can also be inside another format:

- **JSON:** one object in each line, with the text in `message`, `msg`, `log` and other usual names, as the loggers of Java, Node.js, Python and .NET write it, and Docker. The text is also read if the object has each key in its own line. An object with the statement in `sql` or `query`, and the values in `args`, `params`, `parameters` or `bindings`, is read too.
- **The server of PostgreSQL:** its `csvlog` and `jsonlog`, also inside the JSON of CloudNativePG, and syslog and journald, which cut the statements in several lines.

Of the logs that have the values already, you get only the statements, without the rest of the line and with the same comments when something is not sure.

Some of them do not write the values until you ask:

- **Hibernate:** `logging.level.org.hibernate.SQL=debug` and, for version 6, `logging.level.org.hibernate.orm.jdbc.bind=trace`. For version 5, `logging.level.org.hibernate.type.descriptor.sql=trace`.
- **Spring JDBC:** `logging.level.org.springframework.jdbc.core=trace`.
- **Entity Framework Core:** `optionsBuilder.EnableSensitiveDataLogging()`.
- **Prisma:** `log: [{ emit: 'event', level: 'query' }]`, and `prisma.$on('query', (event) => console.log(event))`.
- **Sequelize:** `logQueryParameters: true`.
- **EclipseLink:** `eclipselink.logging.level.sql` as `FINE` and `eclipselink.logging.parameters` as `true`.
- **MikroORM:** `debug: ['query', 'query-params']`.
- **Knex:** `debug: true`, or `DEBUG=knex:query,knex:bindings`.
- **Django:** the logger `django.db.backends` with the level `DEBUG`, and `DEBUG = True`.
- **Laravel:** `DB::enableQueryLog();` before the queries and `dd(DB::getQueryLog());` after them, or `DB::listen(fn ($query) => Log::info($query->sql, $query->bindings));`
- **PostgreSQL:** `log_statement = 'all'` or `log_min_duration_statement`. For the statements that fail, `log_parameter_max_length_on_error = -1`.

## Why not just replace each `?`

- A `?` can be inside a text, a name or a comment, or be an operator of PostgreSQL: `data ? 'key'`.
- A value can have quotes, commas, line breaks or another `?`.
- The lines of several threads are mixed, and Hibernate can write the same statement twice.
- The lines of several programs are mixed too: `docker compose logs`, `heroku logs` and journald write the name of each one before its lines, and `fillsql` reads each program on its own.
- A batch has one statement and many rows of values: you get one statement for each row.
- `x -?` with `-1` is `x --1`, which is a comment.

## When it is not sure, it says so

A value in the wrong place would be worse than no value. If the log does not have all the values, you get the statement and a comment above it:

```sql
-- fillsql: the log does not show 1 of the values
SELECT "Id" FROM "Users" WHERE "CreatedAt" < @now;
```

A `DELETE` that lost its `WHERE` would empty the table. So if a statement changes data and something is not sure, all of it is a comment, and you decide:

```sql
-- fillsql: is the statement complete? The log has other lines in the middle of it
-- fillsql: it changes data, so it is a comment until you have checked it
-- DELETE FROM sessions;
```

That is for a statement that:

- has more or fewer values than places, or a value that the log does not show;
- has other lines in the middle, or ends in the middle: with an open parenthesis, a comma, a dot, `WHERE` or `...`;
- is in a line that is as long as the longest one that some loggers write, such as 1,024 or 16,384 bytes, or in a last line without its end;
- can have the values of another statement, because two of them come before the values and the log does not have the names of the threads;
- has a `\` before a quote, which MySQL reads in another way, or a `\` outside its texts, where no database accepts it.

A `DELETE` or an `UPDATE` that looks complete and has no `WHERE` is ready to run, with a comment that says it.

If the log has nothing after a statement that says that it is whole, such as its values, and it changes data, it is printed five lines later, because the rest of it can come after a line of another thread. A log that was cut just between two conditions, `WHERE a = 1` and `AND b = 2`, looks complete if nothing of the above is there: read a statement before you run it.

If there are fewer values than places, or more in a statement with `?`, nothing is filled. That happens when a log is cut, or in an error of Drizzle or a log of datasource-proxy or EclipseLink, which join the values with commas, if one of them has a comma.

MySQL and MariaDB need `\\` where the other databases need `\`. `fillsql` writes it when the statement has names in backticks. For other statements, use `--mysql`; if you need to decide, a comment tells you.

## How well it works

I collected logs that people pasted in GitHub issues, and in the fourth sample also in pull requests, and wrote a separate checker in Python to say what the result should be. These are the first results with logs that I had not looked at. When the two did not agree, I read the log to see which one was wrong.

| Sample | Statements with values | Filled correctly | Not filled, or incomplete | Wrong without a comment |
| --- | --- | --- | --- | --- |
| First | 1,047 | 1,035 | 10 | 2 |
| Second, after fixing what the first one showed | 583 | 568 | 9 | 6 |
| Third, after fixing what the second one showed | 439 | 435 | 4 | 0 |
| Fourth, after fixing what the third one showed | 588 | 550 | 38 | 0 |

Five of the six wrong ones of the second sample were binary values of Entity Framework Core, written as texts. Most of the logs are from MyBatis, Hibernate, Rails, TypeORM and Entity Framework Core. The second sample had only a few from Hibernate, TypeORM and Prisma. In the third, 347 of the 439 are from Rails, and none from Hibernate or Prisma. In the fourth, most are from Rails, Hibernate, MyBatis and SQLAlchemy, and most of the 38 have a value that the log cuts or only describes, such as `[...]` of Doctrine or `java.io.ByteArrayInputStream@1b2c3d` of MyBatis.

Since the third sample I also check the statements without values, and there the first result was bad:

| Sample | Statements | Right | With a comment | Not printed | Wrong without a comment |
| --- | --- | --- | --- | --- | --- |
| Third, they need no values | 3,246 | 1,257 | 132 | 1,796 | 61 |
| Third, they need values that the log does not have | 1,701 | 3 | 931 | 767 | 0 |
| Fourth, they need no values | 5,933 | 4,944 | 796 | 0 | 193 |
| Fourth, they need values that the log does not have | 922 | 0 | 921 | 1 | 0 |

Almost all of the ones that were not printed in the third are in two forms that `fillsql` did not know: `prisma:query SELECT ...` and `LOG:  statement: ...` of PostgreSQL. The 61 had the next line of the log at their end, such as `(0.3ms)  COMMIT` of Rails, or a word that the terminal had cut in two.

Of the 193 of the fourth, 174 are in one log of PostgreSQL in journald, and had lost all their lines but the first. Most of the others had text of the logger at their end, or a word that the terminal had cut in two. I fix what each sample shows, so none of these logs count as new any more.

Two tests with real databases, with quotes, line breaks, `?`, `$1` and comments inside the values:

- SQLite, with SQLAlchemy: 1,000 rows written from the log were the same as the original ones, and 1,000 queries gave the same results.
- PostgreSQL 17: 9 difficult statements from the log of the server gave the same rows.

## What it does not do

- Values that the log only describes, such as `<16 bytes of binary data>`, stay as a place with a comment.
- A number in quotes is a text for the database. PostgreSQL logs write all values like that, and it understands them.
- In Entity Framework Core, the log does not say if `'0x0102'` was a text or bytes. It is written as bytes.
- Text that someone wrote just after a statement, without an empty line, can look like part of it. So can a stack trace of Python or PHP that comes right after a statement without `;`.
- Old logs of Symfony 2.0, with their values as `([5])`, and statements with a word that the terminal cut in two are printed as they are, without a comment.
- `print_r` writes a null, a false and an empty text in the same way: they stay as a place with a comment. And `dump` writes a tab as `\t`, so in a value it stays as those two letters.
- The errors of Laravel, `(Connection: mysql, SQL: select ... where a = some text)`, have the texts without quotes. `fillsql` puts them, but a text that looks like SQL can end in the wrong place, so there is always a comment. If a row has more values than columns, because of a comma, the texts stay without quotes.
- The `slog` of Go writes the values of pgx as `args="[a b]"`, without quotes, so they are not used. And pgx writes bytes as a text such as `7b7d`: it is written as a text.
- With datasource-proxy and EclipseLink, a text such as `42` looks like a number, because they write no quotes. And a line with several different statements in one batch is not read.
- The formats that you can write for P6Spy, other than its own ones.
- The bytes that GORM writes as `<binary>` are a place with a comment.

Logs have personal data, and so will the result.

If you only need PostgreSQL logs, [pgBadger](https://github.com/darold/pgbadger) can do it too, with `--dump-all-queries`.

## Development

```bash
cargo test
```

The page is in `page/`, with the same program compiled to WebAssembly. It needs `rustup target add wasm32-unknown-unknown`:

```bash
page/build.sh
cd page
npm start
```

If it reads a log wrongly, open an issue with the lines, after changing the private values. [CONTRIBUTING.md](CONTRIBUTING.md) says where each thing is and how to add a kind of log.

## Licence

[MIT](LICENSE)
