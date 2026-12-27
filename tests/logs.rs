//! Runs the program on pieces of real logs, one for each kind.

mod common;

use common::{check, fillsql};

#[test]
fn the_example_of_the_readme() {
    check(
        "\
18:36:00.987 DEBUG [exec-7] org.hibernate.SQL : select * from users where name=? and born<? limit ?
18:36:00.991  INFO [exec-2] c.e.api.Health    : ok
18:36:00.992 TRACE [exec-7] o.h.type.descriptor.sql.BasicBinder : binding parameter [1] as [VARCHAR] - [O'Brien]
18:36:00.992 TRACE [exec-7] o.h.type.descriptor.sql.BasicBinder : binding parameter [2] as [DATE] - [1990-05-24]
18:36:00.992 TRACE [exec-7] o.h.type.descriptor.sql.BasicBinder : binding parameter [3] as [INTEGER] - [10]
",
        "select * from users where name='O''Brien' and born<'1990-05-24' limit 10;\n",
    );
}

#[test]
fn hibernate_5_with_the_statement_in_one_line() {
    check(
        "\
2021-04-20 18:36:00.987 DEBUG 12724 --- [nio-8080-exec-7] org.hibernate.SQL                        : select * from users where id=? and name=? and born<?
2021-04-20 18:36:00.992 TRACE 12724 --- [nio-8080-exec-7] o.h.type.descriptor.sql.BasicBinder      : binding parameter [1] as [BIGINT] - [572]
2021-04-20 18:36:00.992 TRACE 12724 --- [nio-8080-exec-7] o.h.type.descriptor.sql.BasicBinder      : binding parameter [2] as [VARCHAR] - [O'Brien]
2021-04-20 18:36:00.992 TRACE 12724 --- [nio-8080-exec-7] o.h.type.descriptor.sql.BasicBinder      : binding parameter [3] as [TIMESTAMP] - [Thu May 24 17:00:30 CST 2018]
",
        "select * from users where id=572 and name='O''Brien' and born<'2018-05-24 17:00:30';\n",
    );
}

#[test]
fn hibernate_6_with_the_statement_in_several_lines() {
    check(
        "\
12:51:32.110 [main] DEBUG org.hibernate.SQL --
    select
        e1_0.emp_no
    from
        employees e1_0
    where
        e1_0.birth_date=?
    limit
        ?, ?
12:51:32.116 [main] TRACE org.hibernate.orm.jdbc.bind -- binding parameter (1:DATE) <- [1953-09-02]
12:51:32.116 [main] TRACE org.hibernate.orm.jdbc.bind -- binding parameter (2:INTEGER) <- [0]
12:51:32.117 [main] TRACE org.hibernate.orm.jdbc.bind -- binding parameter (3:INTEGER) <- [2]
",
        "select
        e1_0.emp_no
    from
        employees e1_0
    where
        e1_0.birth_date='1953-09-02'
    limit
        0, 2;
",
    );
}

#[test]
fn hibernate_statements_of_two_threads_that_are_mixed() {
    check(
        "\
2021-04-20 18:36:00.001 DEBUG 1 --- [exec-1] org.hibernate.SQL : select a from t where id=?
2021-04-20 18:36:00.002 DEBUG 1 --- [exec-2] org.hibernate.SQL : select b from t where id=?
2021-04-20 18:36:00.003 TRACE 1 --- [exec-1] o.h.type.descriptor.sql.BasicBinder : binding parameter [1] as [BIGINT] - [1]
2021-04-20 18:36:00.004 TRACE 1 --- [exec-2] o.h.type.descriptor.sql.BasicBinder : binding parameter [1] as [BIGINT] - [2]
",
        "select a from t where id=1;\nselect b from t where id=2;\n",
    );
}

#[test]
fn hibernate_prints_the_statement_twice_with_show_sql() {
    let logger = "2021-04-20 18:36:00.001 DEBUG 1 --- [main] org.hibernate.SQL : select a from t where id=?\n";
    let console = "Hibernate: select a from t where id=?\n";
    let binding =
        "2021-04-20 18:36:00.003 TRACE 1 --- [main] o.h.t.d.s.BasicBinder : binding parameter [1] as [BIGINT] - [1]\n";
    check(&format!("{logger}{console}{binding}"), "select a from t where id=1;\n");
    check(&format!("{console}{logger}{binding}"), "select a from t where id=1;\n");
}

#[test]
fn hibernate_with_colours() {
    check(
        "\u{1b}[35m[Hibernate]\u{1b}[0m \n    \u{1b}[34mselect\u{1b}[0m\n        a \n    \u{1b}[34mfrom\u{1b}[0m\n        t\n\
         [Hibernate] select b from t\n[Hibernate] is not a statement here\n",
        "select\n        a \n    from\n        t;\nselect b from t;\n",
    );
}

#[test]
fn hibernate_with_the_time_that_each_statement_took() {
    check(
        "Hibernate: select a from t where b in (1)\nselect a from t where b in (1) (52000 ns)\nCOMMIT (0 ns)\n\
         Hibernate: select c\n    from t (1.5 ms)\n",
        "select a from t where b in (1);\nselect c\n    from t;\n",
    );
}

#[test]
fn hibernate_batch_with_one_statement_and_several_rows() {
    check(
        "\
2021-04-20 18:36:00.001 DEBUG 1 --- [main] org.hibernate.SQL : insert into t (a, b) values (?, ?)
2021-04-20 18:36:00.003 TRACE 1 --- [main] o.h.t.d.s.BasicBinder : binding parameter [1] as [BIGINT] - [1]
2021-04-20 18:36:00.003 TRACE 1 --- [main] o.h.t.d.s.BasicBinder : binding parameter [2] as [VARCHAR] - [x]
2021-04-20 18:36:00.003 TRACE 1 --- [main] o.h.t.d.s.BasicBinder : binding parameter [1] as [BIGINT] - [2]
2021-04-20 18:36:00.003 TRACE 1 --- [main] o.h.t.d.s.BasicBinder : binding parameter [2] as [VARCHAR] - [null]
",
        "insert into t (a, b) values (1, 'x');\ninsert into t (a, b) values (2, NULL);\n",
    );
}

#[test]
fn a_statement_without_its_values_is_kept_and_says_so() {
    check(
        "Hibernate: select a from t where id=?\nHibernate: select 1\n",
        "-- fillsql: the log has no values for this statement, which needs 1\nselect a from t where id=?;\nselect 1;\n",
    );
}

#[test]
fn mybatis() {
    check(
        "\
10:05:50 DEBUG [main] c.e.UserMapper.find : ==>  Preparing: select * from users where id = ? and name in (?, ?) and paid = ? and x = ?
10:05:50 DEBUG [main] c.e.UserMapper.find : ==> Parameters: 1(Integer), Smith, Ann (the first)(String), (String), true(Boolean), null
10:05:50 DEBUG [main] c.e.UserMapper.find : <==      Total: 1
",
        "select * from users where id = 1 and name in ('Smith, Ann (the first)', '') and paid = TRUE and x = NULL;\n",
    );
}

#[test]
fn sqlalchemy_with_names_and_with_several_rows() {
    check(
        "\
2022-08-02 13:17:40,547 INFO sqlalchemy.engine.Engine BEGIN (implicit)
2022-08-02 13:17:40,550 INFO sqlalchemy.engine.Engine SELECT team.id
FROM team
WHERE team.name = %(name_1)s AND team.code LIKE 'a%%'
2022-08-02 13:17:40,551 INFO sqlalchemy.engine.Engine [generated in 0.00007s] {'name_1': \"O'Brien\"}
2022-08-02 13:17:40,551 INFO sqlalchemy.engine.Engine INSERT INTO team (id, name) VALUES (?, ?)
2022-08-02 13:17:40,551 INFO sqlalchemy.engine.Engine [cached since 0.1s ago] [(7, 'foo'), (8, None)]
2022-08-02 13:17:40,551 INFO sqlalchemy.engine.Engine COMMIT
",
        "\
SELECT team.id
FROM team
WHERE team.name = 'O''Brien' AND team.code LIKE 'a%';
INSERT INTO team (id, name) VALUES (7, 'foo');
INSERT INTO team (id, name) VALUES (8, NULL);
",
    );
}

#[test]
fn sqlalchemy_with_two_loggers() {
    check(
        "\
2026-03-17 13:02:55,134 INFO sqlalchemy.engine.Engine DELETE FROM team
WHERE id = $1

DELETE FROM team
WHERE id = $1

2026-03-17 13:02:55,134 INFO sqlalchemy.engine.Engine [generated in 0.00005s] (7,)
[generated in 0.00005s] (7,)
",
        "DELETE FROM team\nWHERE id = 7;\n",
    );
}

#[test]
fn sqlalchemy_error() {
    check(
        "\
sqlalchemy.exc.IntegrityError: (sqlite3.IntegrityError) UNIQUE constraint failed: team.id
[SQL: INSERT INTO team (id, name) VALUES (?, ?)]
[parameters: (7, 'foo')]
(Background on this error at: https://sqlalche.me/e/20/gkpj)
",
        "INSERT INTO team (id, name) VALUES (7, 'foo');\n",
    );
}

#[test]
fn rails_with_the_statement_below() {
    check(
        "\
   User Load (0.1ms)  
       SELECT
           \"users\".*
       FROM users
       WHERE id = ?  [[\"id\", 1]]
   Post Load (0.1ms)  
       SELECT
           count(*)
  ↳ app/models/post.rb:8
",
        "SELECT\n           \"users\".*\n       FROM users\n       WHERE id = 1;\nSELECT\n           count(*);\n",
    );
}

#[test]
fn rails_with_a_transaction() {
    check(
        "   (0.1ms)  BEGIN\n  User Destroy (0.7ms)  DELETE FROM users WHERE id = 22\n   (3.4ms)  COMMIT\n",
        "DELETE FROM users WHERE id = 22;\n",
    );
}

#[test]
fn rails_with_colours() {
    check(
        "  \u{1b}[1m\u{1b}[36mUser Load (0.3ms)\u{1b}[0m  \u{1b}[1m\u{1b}[34mSELECT \"users\".* FROM \"users\" WHERE \"users\".\"email\" = $1 LIMIT $2\u{1b}[0m  [[\"email\", \"a@b.c\"], [\"LIMIT\", 1]]\n",
        "SELECT \"users\".* FROM \"users\" WHERE \"users\".\"email\" = 'a@b.c' LIMIT 1;\n",
    );
}

#[test]
fn rails_with_sql_server_and_oracle() {
    let sql_server = "EXEC sp_executesql N'INSERT INTO [users] ([name], [age]) VALUES (@0, @1)', \
                      N'@0 nvarchar(4000), @1 int', @0 = N'O''Brien', @1 = 5";
    for values in ["  [[\"name\", nil], [\"age\", nil]]", "  [[\"name\", \"O'Brien\"], [\"age\", 5]]", ""] {
        check(&format!("  User Create (0.9ms)  {sql_server}{values}\n"), &format!("{sql_server};\n"));
    }
    check(
        "  User Load (2.3ms)  SELECT * FROM \"T\" WHERE \"ID\" = :a1 AND ROWNUM <= :a2  [[\"id\", 7], [\"LIMIT\", 1]]\n",
        "SELECT * FROM \"T\" WHERE \"ID\" = 7 AND ROWNUM <= 1;\n",
    );
}

#[test]
fn spring_jdbc_with_two_threads() {
    check(
        "\
2024-05-22T11:23:00.022+02:00 DEBUG 66780 --- [app] [  task-1] o.s.jdbc.core.JdbcTemplate : Executing prepared SQL query
2024-05-22T11:23:00.022+02:00 DEBUG 66780 --- [app] [  task-1] o.s.jdbc.core.JdbcTemplate : Executing prepared SQL statement [SELECT [a]
FROM [t]
WHERE b = ? and c = ? and d > ?
]
2024-05-22T11:23:00.022+02:00 DEBUG 66780 --- [app] [  task-2] o.s.jdbc.core.JdbcTemplate : Executing prepared SQL statement [DELETE FROM t WHERE a = ?] []
2024-05-22T11:23:00.022+02:00 TRACE 66780 --- [app] [  task-1] o.s.jdbc.core.StatementCreatorUtils : Setting SQL statement parameter value: column index 1, parameter value [it's [1],
two], value class [java.lang.String], SQL type 12
2024-05-22T11:23:00.022+02:00 TRACE 66780 --- [app] [  task-2] o.s.jdbc.core.StatementCreatorUtils : Setting SQL statement parameter value: column index 1, parameter value [42], value class [java.lang.Integer], SQL type unknown []
2024-05-22T11:23:00.022+02:00 TRACE 66780 --- [app] [  task-1] o.s.jdbc.core.StatementCreatorUtils : Setting SQL statement parameter value: column index 2, parameter value [null], value class [null], SQL type 12
2024-05-22T11:23:00.022+02:00 TRACE 66780 --- [app] [  task-1] o.s.jdbc.core.StatementCreatorUtils : Setting SQL statement parameter value: column index 3, parameter value [2024-05-22T09:23:00Z], value class [java.time.Instant], SQL type unknown
",
        "\
DELETE FROM t WHERE a = 42;
SELECT [a]
FROM [t]
WHERE b = 'it''s [1],
two' and c = NULL and d > '2024-05-22T09:23:00Z';
",
    );
}

#[test]
fn spring_jdbc_with_the_end_in_the_last_line() {
    check(
        "\
Executing prepared SQL statement [DELETE FROM t
WHERE a = ?]
12:00:00.001 TRACE [main] o.s.jdbc.core.StatementCreatorUtils - Setting SQL statement parameter value: column index 1, parameter value [5], value class [java.lang.Long], SQL type -5
12:00:00.002 DEBUG [main] o.s.jdbc.core.JdbcTemplate - Executing SQL update [DELETE FROM t
WHERE a = 1
12:00:00.003 DEBUG [main] o.s.jdbc.core.JdbcTemplate - SQL update affected 1 rows
",
        "\
DELETE FROM t
WHERE a = 5;
-- fillsql: is the statement complete? The log has other lines in the middle of it
-- fillsql: it changes data, so it is a comment until you have checked it
-- DELETE FROM t
-- WHERE a = 1;
",
    );
}

#[test]
fn spring_jdbc_with_a_batch_and_without_values() {
    check(
        "\
Executing SQL query [SELECT 1]
Executing SQL batch update [INSERT INTO t (a, b) VALUES (?, ?)]
Setting SQL statement parameter value: column index 1, parameter value [1], value class [java.lang.Long], SQL type -5
Setting SQL statement parameter value: column index 2, parameter value [true], value class [java.lang.Boolean], SQL type unknown
Setting SQL statement parameter value: column index 1, parameter value [2], value class [java.lang.Long], SQL type -5
Setting SQL statement parameter value: column index 2, parameter value [[B@1b2c3d], value class [[B], SQL type unknown
Executing prepared SQL statement [SELECT a FROM t WHERE b = ?]
",
        "\
SELECT 1;
INSERT INTO t (a, b) VALUES (1, TRUE);
-- fillsql: the log does not show 1 of the values
-- fillsql: it changes data, so it is a comment until you have checked it
-- INSERT INTO t (a, b) VALUES (2, ?);
-- fillsql: the log has no values for this statement, which needs 1
SELECT a FROM t WHERE b = ?;
",
    );
}

#[test]
fn nhibernate() {
    check(
        r#"NHibernate: SELECT u.Id FROM Users u WHERE u.Name=@p0 and u.Age>@p1;@p0 = 'O'Brien, @p1 = 'x'' [Type: String (4000:0:0)], @p1 = 42 [Type: Int32 (0:0:0)]
NHibernate: SELECT u.Id FROM Users u WHERE u.DeletedAt IS NULL
NHibernate: INSERT INTO Users (Id, Price, Active, Born) VALUES (@p0, @p1, @p2, @p3); select SCOPE_IDENTITY();@p0 = 572b5502-18cb-40b3-bb96-63be343817c8 [Type: Guid (0:0:0)], @p1 = NULL [Type: Decimal (0:0:0)], @p2 = True [Type: Boolean (0:0:0)], @p3 = 2015-09-23T00:00:00.0000000 [Type: DateTime (0:0:0)]
2020-03-26 15:59:02,965 [22] DEBUG NHibernate.SQL [(null)] - UPDATE [R] SET [A] = @p0 WHERE [V] = @p1;@p0 = 2 [Type: Int32 (0:0:0)], @p1 = 0x00459B1A [Type: Binary (8000:0:0)]
2020-03-26 15:59:02,970 [22] DEBUG NHibernate.Transaction.AdoTransaction - Enlist Command
"#,
        "\
SELECT u.Id FROM Users u WHERE u.Name='O''Brien, @p1 = ''x''' and u.Age>42;
SELECT u.Id FROM Users u WHERE u.DeletedAt IS NULL;
INSERT INTO Users (Id, Price, Active, Born) VALUES ('572b5502-18cb-40b3-bb96-63be343817c8', NULL, 1, '2015-09-23T00:00:00.0000000'); select SCOPE_IDENTITY();
UPDATE [R] SET [A] = 2 WHERE [V] = 0x00459B1A;
",
    );
}

#[test]
fn nhibernate_with_the_statement_in_several_lines() {
    check(
        "\
NHibernate:
    update
        \"Product\"
    set
        Active=:p0
    where
        Name=:p1;
    :p0 = True [Type: Boolean (0:0:0)], :p1 = 'one
two' [Type: String (0:0:0)]
info: NHibernate.SQL[0]
      Batch commands:
      command 0:INSERT INTO `t` (`a`) VALUES (?p0);?p0 = 'x' [Type: String (36:0:0)]
      command 1:INSERT INTO `t` (`a`) VALUES (?p0);?p0 = NULL [Type: String (36:0:0)]
",
        "\
update
        \"Product\"
    set
        Active=TRUE
    where
        Name='one
two';
INSERT INTO `t` (`a`) VALUES ('x');
INSERT INTO `t` (`a`) VALUES (NULL);
",
    );
}

#[test]
fn nhibernate_without_all_the_values() {
    check(
        "NHibernate: SELECT a FROM t WHERE b=@p0 and c=@p1;@p0 = System.Byte[] [Type: Binary (0:0:0)], @p1 = 1,5 [Typ\n",
        "-- fillsql: the log does not show 2 of the values\nSELECT a FROM t WHERE b=@p0 and c=@p1;\n",
    );
    check(
        "NHibernate: SELECT a FROM t WHERE b=@p0\n",
        "-- fillsql: the log does not show 1 of the values\nSELECT a FROM t WHERE b=@p0;\n",
    );
}

#[test]
fn typeorm_and_drizzle() {
    check(
        "\
query: SELECT \"id\" FROM \"user\" WHERE \"id\" = $1 AND \"tags\" && $2 -- PARAMETERS: [42,[\"a\",\"b\"]]
query: COMMIT
Query: insert into `users` (`id`, `data`) values (?, ?) -- params: [1, \"{\\\"a\\\":\\\"\\\\n\\\"}\"]
",
        "\
SELECT \"id\" FROM \"user\" WHERE \"id\" = 42 AND \"tags\" && '{\"a\",\"b\"}';
insert into `users` (`id`, `data`) values (1, '{\"a\":\"\\\\n\"}');
",
    );
}

#[test]
fn hibernate_with_the_line_of_the_program_after_the_logger() {
    check(
        "\
2024-12-16 17:26:51.309 [DEBUG] [] [9233716f] 1 --  org.hibernate.SQL            Line:135 :  insert into t (a) values (?)
2024-12-16 17:26:51.310 [TRACE] [] [9233716f] 1 --  org.hibernate.orm.jdbc.bind  Line:24  :  binding parameter (1:VARCHAR) <- [x]
",
        "insert into t (a) values ('x');\n",
    );
}

#[test]
fn jooq_with_one_space_before_the_colon() {
    check(
        "\
org.jooq.tools.LoggerListener : Executing query : select * from t where a = ?
org.jooq.tools.LoggerListener : -> with bind values : select * from t where a = 1
",
        "select * from t where a = 1;\n",
    );
}

#[test]
fn typeorm_in_nestjs_with_an_error() {
    check(
        "error - [TypeORM] Query error: SELECT a FROM t WHERE b = $1 -- PARAMETERS: [2]\n",
        "SELECT a FROM t WHERE b = 2;\n",
    );
}

#[test]
fn places_with_a_number_after_a_question_mark() {
    check(
        "query: UPDATE t SET a = ?2 WHERE b = ?1 AND c <> ?2 -- PARAMETERS: [1,\"x\"]\n",
        "UPDATE t SET a = 'x' WHERE b = 1 AND c <> 'x';\n",
    );
}

#[test]
fn typeorm_with_a_statement_without_values_before_another_one() {
    check("query: SELECT 1\nquery: SELECT ? -- PARAMETERS: [2]\n", "SELECT 1;\nSELECT 2;\n");
}

#[test]
fn error_of_drizzle() {
    check(
        "Error: Failed query: select \"id\" from \"user\" where \"name\" = $1 and \"age\" > $2\nparams: Ann,30\n",
        "select \"id\" from \"user\" where \"name\" = 'Ann' and \"age\" > 30;\n",
    );
}

#[test]
fn prisma() {
    let expected = "SELECT \"id\" FROM \"User\" WHERE \"at\" < '2024-01-02 10:30:05 UTC' LIMIT 5;\n";
    check(
        "Query: SELECT \"id\" FROM \"User\" WHERE \"at\" < $1 LIMIT $2\nParams: [2024-01-02 10:30:05 UTC,5]\nDuration: 3ms\n",
        expected,
    );
    check(
        "{\n  query: 'SELECT \"id\" FROM \"User\" WHERE \"at\" < $1 LIMIT $2',\n  params: '[2024-01-02 10:30:05 UTC,5]',\n}\n",
        expected,
    );
}

#[test]
fn entity_framework() {
    check(
        "\
info: Microsoft.EntityFrameworkCore.Database.Command[20101]
      Executed DbCommand (3ms) [Parameters=[@p0='42', @p1='it's, @p2='x'' (Size = 4000), @p3='True', @p4=NULL (DbType = Int32)], CommandType='Text', CommandTimeout='30']
      SELECT [u].[Id]
      FROM [Users] AS [u]
      WHERE [u].[Id] = @p0 AND [u].[Name] = @p1 AND [u].[On] = @p3 AND [u].[Z] = @p4
info: Microsoft.Hosting.Lifetime[0]
",
        "\
SELECT [u].[Id]
FROM [Users] AS [u]
WHERE [u].[Id] = 42 AND [u].[Name] = 'it''s, @p2=''x''' AND [u].[On] = 1 AND [u].[Z] = NULL;
",
    );
}

#[test]
fn entity_framework_that_hides_the_values() {
    check(
        "\
[16:12:31 INF] Executed DbCommand (0ms) [Parameters=[@now='?' (DbType = DateTime)], CommandType='Text', CommandTimeout='30']
SELECT 1 WHERE 2 < @now
",
        "-- fillsql: the log does not show 1 of the values\nSELECT 1 WHERE 2 < @now;\n",
    );
}

#[test]
fn postgresql_server() {
    check(
        "\
2025-08-21 17:15:29.445 IST [20115] LOG:  duration: 0.1 ms  bind S_1: SELECT data ? 'a'
\tFROM t WHERE name = $1 AND id = $2
2025-08-21 17:15:29.445 IST [20115] DETAIL:  parameters: $1 = 'O''Brien', $2 = NULL
2025-08-21 17:15:29.446 IST [20115] LOG:  execute S_1/C_2: SELECT data ? 'a'
\tFROM t WHERE name = $1 AND id = $2
2025-08-21 17:15:29.446 IST [20115] DETAIL:  parameters: $1 = 'O''Brien', $2 = NULL
",
        "SELECT data ? 'a'\nFROM t WHERE name = 'O''Brien' AND id = NULL;\n",
    );
}

#[test]
fn postgresql_with_a_spare_value_and_the_second_line_cut() {
    check(
        "\
2025-10-02 10:24:11.971 GMT [3443594] LOG:  execute <unnamed>:
\t  SELECT $1 /* traceparent=$2 */
DETAIL:  Parameters: $1 = 'a', $2 = '00-5bd6'
",
        "\
-- fillsql: is the statement complete? It does not use 1 of the values in the log
SELECT 'a' /* traceparent=$2 */;
",
    );
}

#[test]
fn postgresql_statements_that_have_their_values() {
    check(
        "\
2025-08-21 17:15:29.445 IST [20115] LOG:  statement: SELECT a
\tFROM t WHERE b = 'execute x: 1'
2025-08-21 17:15:29.446 IST [20115] LOG:  duration: 0.151 ms
2025-08-21 17:15:29.447 IST [20115] LOG:  duration: 0.2 ms  statement: UPDATE t SET a = 1 WHERE b = 2;
2025-08-21 17:15:29.448 IST [20115] LOG:  execute S_1: SELECT 'statement: 2'
",
        "\
SELECT a
FROM t WHERE b = 'execute x: 1';
UPDATE t SET a = 1 WHERE b = 2;
SELECT 'statement: 2';
",
    );
}

#[test]
fn an_operator_of_a_statement_that_has_its_values_is_not_a_place() {
    check("LOG:  statement: DELETE FROM t WHERE a ? 'b'\n", "DELETE FROM t WHERE a ? 'b';\n");
}

#[test]
fn django() {
    check(
        "\
[23/Aug/2019 09:15:10] DEBUG [django.db.backends:89] (0.002) SELECT \"id\" FROM \"app_url\" WHERE \"a\" LIKE '%so?%' LIMIT 21; args=('%so?%', 21); alias=default
(0.000) BEGIN; args=None; alias=default
DEBUG    django.db.backends:utils.py:114 (0.001) UPDATE \"app_url\"
SET \"url\" = 'a; b'
WHERE \"id\" = 2; args=('a; b', 2)
",
        "\
SELECT \"id\" FROM \"app_url\" WHERE \"a\" LIKE '%so?%' LIMIT 21;
UPDATE \"app_url\"
SET \"url\" = 'a; b'
WHERE \"id\" = 2;
",
    );
}

#[test]
fn django_with_texts_that_have_no_quotes() {
    check(
        "(0.001) SELECT 1 FROM [t] WHERE [a] = Ann AND [b] = 2; args=('Ann', 2); alias=default\n",
        "\
-- fillsql: are its texts right? The log has them without quotes, so it does not say where each one ends
SELECT 1 FROM [t] WHERE [a] = Ann AND [b] = 2;
",
    );
}

#[test]
fn django_with_places_that_have_no_values() {
    check(
        "(0.001) SELECT 1 WHERE a = %s; args=[(1,), (2,)]\n",
        "-- fillsql: the log has no values for this statement, which needs 1\nSELECT 1 WHERE a = %s;\n",
    );
}

#[test]
fn gorm() {
    check(
        "\
2026/11/30 13:25:55 /app/main.go:21 SLOW SQL >= 200ms
[269.112ms] [rows:1] SELECT * FROM `users` WHERE name = 'it''s?'
2026/11/30 13:25:56 /app/main.go:22
[0.091ms] [rows:-] INSERT INTO `files` (`data`) VALUES ('<binary>')
",
        "\
SELECT * FROM `users` WHERE name = 'it''s?';
-- fillsql: the log has no values for this statement, which needs 1
-- fillsql: it changes data, so it is a comment until you have checked it
-- INSERT INTO `files` (`data`) VALUES (?);
",
    );
}

#[test]
fn jooq() {
    check(
        "\
10:42:09,972 DEBUG [org.jooq.tools.LoggerListener ] - Executing query          : select 1 from dual
10:42:09,973 DEBUG [org.jooq.tools.LoggerListener ] - Fetched result           : +----+
10:42:09,974 DEBUG [org.jooq.tools.LoggerListener ] - Executing query          : select 'a' where b = ?
10:42:09,975 DEBUG [org.jooq.tools.LoggerListener ] - Executing query          : 
delete from t
where c = ?
10:42:09,976 DEBUG [org.jooq.tools.LoggerListener ] - -> with bind values      : select 'a' where b = 'it''s'
10:42:09,977 DEBUG [org.jooq.tools.LoggerListener ] - -> with bind values      : 
delete from t
where c = 5
10:42:09,978 DEBUG [org.jooq.tools.LoggerListener ] - Affected row(s)          : 1
",
        "select 1 from dual;\nselect 'a' where b = 'it''s';\ndelete from t\nwhere c = 5;\n",
    );
}

#[test]
fn jooq_with_values_that_it_has_cut() {
    check(
        "\
LoggerListener : Executing query          : select ?
LoggerListener : -> with bind values      : select 'aa...' -- Bind values may have been abbreviated for DEBUG logging.
",
        "\
-- fillsql: are its values complete? The log says that it can have only the start of the long ones
select 'aa...';
",
    );
}

#[test]
fn doctrine_in_the_log_of_symfony() {
    check(
        r#"[2024-01-27 09:12:50] doctrine.DEBUG: SELECT a FROM t WHERE b [1] = ? AND c IN (?) [5,["x","it's"]] []
[2024-01-27 09:12:51] doctrine.DEBUG: "COMMIT" [] []
[2024-01-27 09:12:52] doctrine.DEBUG: DELETE FROM t WHERE a = ? AND b = ? {"1":"one","2":null} {"token":"a1"}
[2024-01-27 09:12:53] doctrine.DEBUG: SELECT ?, ?, ? ["This text is longer than th [...]","(binary value)","[object] (App\\Id: 5)"] []
"#,
        "\
SELECT a FROM t WHERE b [1] = 5 AND c IN ('x', 'it''s');
DELETE FROM t WHERE a = 'one' AND b = NULL;
-- fillsql: the log does not show 3 of the values
SELECT ?, ?, ?;
",
    );
}

#[test]
fn doctrine_with_the_statement_in_the_context() {
    check(
        r#"[2024-01-27T09:12:50+01:00] doctrine.DEBUG: Executing statement: SELECT a FROM t WHERE b = ? (parameters: array{"1":"x"}, types: array{"1":2}) {"sql":"SELECT a\nFROM t WHERE b = ?","params":{"1":"x"},"types":{"1":2}} []
[2024-01-27T09:12:51+01:00] doctrine.DEBUG: Executing query: SELECT a ? 'b' {"sql":"SELECT a ? 'b'"} []
[2024-01-27T09:12:52+01:00] doctrine.DEBUG: Executing statement: SELECT :id (parameters: array{"id":4}, types: array{"id":1}) {"sql":"SELECT :id","params":{"id":4},"types":{"id":1}} []
"#,
        "SELECT a\nFROM t WHERE b = 'x';\nSELECT a ? 'b';\nSELECT 4;\n",
    );
}

#[test]
fn error_of_doctrine() {
    check(
        r#"An exception occurred while executing 'SELECT 'a'
FROM t WHERE b = ?' with params ["1", 2]:
An exception occurred while executing 'SELECT a FROM t WHERE b = ?' with params ["x"]: SQLSTATE[42S22]: Column not found
An exception occurred while executing 'SELECT 1':
An exception occurred while executing 'DELETE FROM t WHERE a = ?' with params ["cut by the
terminal"]:
"#,
        "\
-- fillsql: not filled, because it has 1 places and the log has 2 values
SELECT 'a'
FROM t WHERE b = ?;
SELECT a FROM t WHERE b = 'x';
SELECT 1;
-- fillsql: the log has no values for this statement, which needs 1
-- fillsql: it changes data, so it is a comment until you have checked it
-- DELETE FROM t WHERE a = ?;
",
    );
}

#[test]
fn laravel_with_a_listener() {
    check(
        "[2021-01-14 16:12:53] local.INFO: select * from `t` where `a` >= ? and `b` = ? [77,\"x\"] \n",
        "select * from `t` where `a` >= 77 and `b` = 'x';\n",
    );
}

#[test]
fn messages_that_start_with_a_word_of_sql() {
    check(
        r#"[2021-01-14 16:12:53] local.INFO: Delete old files [] []
[2021-01-14 16:12:53] local.INFO: Update finished {"id":5}
[2021-01-14 16:12:53] local.ERROR: Call to a member function getImage() on null {"exception":"[object] (Error(code: 0))"}
[2021-01-14 16:12:53] local.INFO: Update t set a = ? where b = ? [1,2]
"#,
        "Update t set a = 1 where b = 2;\n",
    );
}

#[test]
fn sequelize() {
    check(
        r#"Executing (default): SELECT 1+1 AS result
Executing (4c95632a-e04e-4156-adee-9b66d276f143): SELECT * FROM "t" WHERE "a" = $1 AND "b" = $2; "x; y", 5
Executed (default): UPDATE `t` SET `a`=?,`b`=? WHERE `c` = ?; null, {"d":[1]}, 3 Elapsed time: 4ms
  sequelize:sql:mysql Executing (default): INSERT INTO `t` (`a`) VALUES (?); "2017-12-24 00:00:00" +0ms
  sequelize:sql:mysql Executed (default): INSERT INTO `t` (`a`) VALUES (?); "2017-12-24 00:00:00" +12ms
Executing (default): INSERT INTO t (a) VALUES ($1);
Executing (default): SELECT 'a { b: c' AS a, 2 AS b; { plain: false,
  raw: false }
"#,
        "\
SELECT 1+1 AS result;
SELECT * FROM \"t\" WHERE \"a\" = 'x; y' AND \"b\" = 5;
UPDATE `t` SET `a`=NULL,`b`='{\"d\":[1]}' WHERE `c` = 3;
INSERT INTO `t` (`a`) VALUES ('2017-12-24 00:00:00');
-- fillsql: the log has no values for this statement, which needs 1
-- fillsql: it changes data, so it is a comment until you have checked it
-- INSERT INTO t (a) VALUES ($1);
SELECT 'a { b: c' AS a, 2 AS b;
",
    );
}

#[test]
fn knex() {
    check(
        "\
query: {
  method: 'select',
  options: {},
  bindings: [
    'it\\'s', 5
  ],
  output: [Function: output],
  sql: 'select *\\n' +
    'from `t` where `a` = ? limit ?'
}
_query: { sql: 'SAVEPOINT trx3;', bindings: undefined }
query: { sql: 'DROP TABLE \"t\"', bindings: [] }
",
        "select *\nfrom `t` where `a` = 'it''s' limit 5;\nDROP TABLE \"t\";\n",
    );
}

#[test]
fn knex_with_debug() {
    check(
        "\
2021-08-20T03:18:24.427Z knex:query BEGIN; trx28575
2021-08-20T03:18:24.427Z knex:bindings undefined trx28575
2021-08-20T03:18:24.428Z knex:query update `t` set `a` = ? where `b` = ? trx28575
2021-08-20T03:18:24.428Z knex:bindings [ 'x', 2 ] trx28575
  knex:query select 1 undefined +3ms
  knex:tx trx2: releasing connection +0ms
",
        "update `t` set `a` = 'x' where `b` = 2;\nselect 1;\n",
    );
}

#[test]
fn pgx() {
    check(
        r#"6:27PM INF Query args=["it's",42,null] commandTag="SELECT 1" module=pgx pid=373 sql="-- name: Get :one\nselect \"a\" from t where b = $1 and c = $2 and d = $3"
6:28PM INF Query args=["ab (truncated 90 bytes)",{"Name":"x"}] module=pgx sql="select $1, $2"
time=2024-04-10T04:22:42.594+05:30 level=INFO msg=Query sql="select $1" args="[<nil>]"
"#,
        "\
-- name: Get :one
select \"a\" from t where b = 'it''s' and c = 42 and d = NULL;
-- fillsql: the log does not show 2 of the values
select ?, ?;
-- fillsql: the log has no values for this statement, which needs 1
select $1;
",
    );
}

#[test]
fn sqlx() {
    check(
        r#"[2024-04-15T06:32:15Z DEBUG sqlx::query] summary="PRAGMA foreign_keys = ON; …" db.statement="\n\nPRAGMA foreign_keys = ON;\n" rows_affected=0
[2024-04-15T06:32:15Z DEBUG sqlx::query] summary="SELECT a FROM t …" db.statement="\n\nSELECT\n  a\nFROM t\n" rows_affected=0
[2024-04-15T06:32:15Z DEBUG sqlx::query] summary="SELECT 1" db.statement="" rows_affected=0
"#,
        "SELECT\n  a\nFROM t;\nSELECT 1;\n",
    );
}

#[test]
fn datasource_proxy() {
    check(
        "\
12:00:00 DEBUG SLF4JQueryLoggingListener - Name:, Connection:3, Time:1, Success:True, Type:Prepared, Batch:False, QuerySize:1, BatchSize:0, Query:[\"select a from t where b = ? and c = ? and d = ?\"], Params:[(it's,42,NULL(BIGINT))]
\tTime:1, Success:True, Type:Prepared, Batch:True, QuerySize:1, BatchSize:2, Query:[\"
    insert
    into
        t
        (a, b)
    values
        (?, ?)\"], Params:[(1,x),(2,true)]
Query:[\"select count(*) from t\"], Params:[()]
Query:[\"update t set a = ? where b = ?\"]
Params:[(one, two,3)]
Query:[\"select ?\"]
Params:[([B@70d21742)]
",
        "\
select a from t where b = 'it''s' and c = 42 and d = NULL;
insert
    into
        t
        (a, b)
    values
        (1, 'x');
insert
    into
        t
        (a, b)
    values
        (2, TRUE);
select count(*) from t;
-- fillsql: not filled, because it has 2 places and the log has 3 values
-- fillsql: it changes data, so it is a comment until you have checked it
-- update t set a = ? where b = ?;
-- fillsql: the log does not show 1 of the values
select ?;
",
    );
}

#[test]
fn datasource_proxy_without_its_end() {
    check(
        "Query:[\"delete from t\nwhere a = ?\n12:00:00 INFO other\n",
        "\
-- fillsql: is the statement complete? The log has other lines in the middle of it
-- fillsql: the log has no values for this statement, which needs 1
-- fillsql: it changes data, so it is a comment until you have checked it
-- delete from t
-- where a = ?;
",
    );
}

#[test]
fn p6spy() {
    check(
        "\
1700000000|3|statement|connection 4|url jdbc:h2:mem|SELECT 'a|b' || c FROM t WHERE d = ?|SELECT 'a|b' || c FROM t WHERE d = 'x|y'
1700000001|0|commit|connection 4|url jdbc:h2:mem||
12:00:00.123 INFO p6spy : 1700000002|3|statement|connection 4|DELETE FROM t WHERE a = ?|DELETE FROM t WHERE a = 5
",
        "SELECT 'a|b' || c FROM t WHERE d = 'x|y';\nDELETE FROM t WHERE a = 5;\n",
    );
}

#[test]
fn p6spy_in_several_lines() {
    check(
        "\
#1700000000 | took 3ms | statement | connection 4| url jdbc:h2:mem
DELETE FROM t
WHERE a = ? AND b = ?
DELETE FROM t
WHERE a = 'one;
two' AND b = 2;
#1700000001 | took 0ms | commit | connection 4| url jdbc:h2:mem

;
#1700000002 | took 3ms | statement | connection 4| url jdbc:h2:mem
SELECT ?
SELECT 1
12:00:00 INFO other line
",
        "DELETE FROM t\nWHERE a = 'one;\ntwo' AND b = 2;\nSELECT 1;\n",
    );
}

#[test]
fn prisma_without_values() {
    check(
        "\
prisma:info Starting a postgresql pool with 17 connections.
prisma:query BEGIN
prisma:query SELECT \"id\" FROM \"User\" WHERE \"id\" = $1 LIMIT $2
prisma:query SELECT 1
prisma:query COMMIT
",
        "\
-- fillsql: the log has no values for this statement, which needs 2
SELECT \"id\" FROM \"User\" WHERE \"id\" = $1 LIMIT $2;
SELECT 1;
",
    );
}

#[test]
fn efcore_with_a_tag_and_an_empty_line() {
    let expected = "-- users by id\n\nSELECT 1\nWHERE 1 = 1;\n";
    let header = "Executed DbCommand (2ms) [Parameters=[@id='1'], CommandType='Text', CommandTimeout='30']";
    let console =
        format!("      {header}\n      -- users by id\n\n      SELECT 1\n      WHERE 1 = @id\ninfo: Next[1]\n");
    check(&console, expected);
    let file = format!("12:00:00 [INF] {header}\n-- users by id\n\nSELECT 1\nWHERE 1 = @id\n\nThat was the query.\n");
    check(&file, expected);
}

#[test]
fn efcore_with_its_other_messages() {
    let header = "Executed DbCommand (2ms) [Parameters=[], CommandType='Text', CommandTimeout='30']";
    for message in
        ["Creating DbCommand for 'ExecuteNonQuery'.", "A data reader was disposed.", "Committing transaction."]
    {
        check(&format!("{header}\nIF @@ERROR <> 0 SET NOEXEC ON\n{message}\n"), "IF @@ERROR <> 0 SET NOEXEC ON;\n");
    }
}

#[test]
fn efcore_with_the_formats_of_serilog() {
    check(
        "\
[ERRO] db.ef: Failed executing DbCommand (0ms) [Parameters=[], CommandType='Text', CommandTimeout='30']
SELECT 1
[DEBG] app: Ready in 3ms
[15:09:34.595  ERR][]: Failed executing DbCommand (2ms) [Parameters=[], CommandType='Text', CommandTimeout='30']
SELECT TOP(1) [a].[Id]
FROM [Accounts] AS [a]  Microsoft.EntityFrameworkCore.Database.Command
",
        "SELECT 1;\nSELECT TOP(1) [a].[Id]\nFROM [Accounts] AS [a];\n",
    );
}

#[test]
fn efcore_with_two_values_of_the_same_name() {
    check(
        "Executed DbCommand (2ms) [Parameters=[p0='1', p1='2', @p0='3'], CommandType='Text']\nSELECT @p0, @p1\n",
        "-- fillsql: the log does not show 1 of the values\nSELECT @p0, 2;\n",
    );
}

#[test]
fn sqlalchemy_with_a_line_of_something_else_in_the_middle() {
    check(
        "\
2024-03-21 04:23:25,559 INFO sqlalchemy.engine.Engine DELETE FROM t
2024-03-21 04:23:25,559 INFO api.other hello
WHERE old
2024-03-21 04:23:25,559 INFO sqlalchemy.engine.Engine [raw sql] {}
",
        "\
-- fillsql: is the statement complete? The log has other lines in the middle of it
-- fillsql: it changes data, so it is a comment until you have checked it
-- DELETE FROM t;
",
    );
}

#[test]
fn efcore_writes_some_statements_before_and_after_they_run() {
    let values = "[Parameters=[@id='1'], CommandType='Text', CommandTimeout='30']\nSELECT @id\n";
    check(
        &format!("Executed DbCommand (1ms) {values}Executing DbCommand {values}Executed DbCommand (1ms) {values}"),
        "SELECT 1;\nSELECT 1;\n",
    );
}

#[test]
fn efcore_with_bytes() {
    let header = "Executed DbCommand (1ms) [Parameters=[@a='0x00FF', @b='0x8950...', @c='0xyz'], CommandType='Text']";
    let note = "-- fillsql: the log does not show 1 of the values\n";
    check(&format!("{header}\nSELECT [x], @a, @b, @c\n"), &format!("{note}SELECT [x], 0x00FF, @b, '0xyz';\n"));
    check(&format!("{header}\nSELECT @a, @b, @c\n"), &format!("{note}SELECT X'00ff', @b, '0xyz';\n"));
}

#[test]
fn half_a_statement_of_javascript_is_not_printed() {
    check("{\n  query: 'delete from t ' +\n    'where id = $1',\n  params: '[1]'\n}\n", "");
}

#[test]
fn heroku_and_docker_compose_write_a_name_first() {
    let expected = "SELECT a\nFROM t\nWHERE id = 3;\n";
    for name in ["api-1     | ", "2021-06-03T16:52:39.457130+00:00 app[web.1]: "] {
        let log = [
            "2024-03-21 04:23:25,559 INFO sqlalchemy.engine.Engine SELECT a",
            "FROM t",
            "WHERE id = ?",
            "2024-03-21 04:23:25,559 INFO sqlalchemy.engine.Engine [raw sql] (3,)",
        ];
        check(&log.map(|line| format!("{name}{line}\n")).concat(), expected);
    }
}

#[test]
fn a_line_of_docker_compose_that_the_terminal_has_cut() {
    check(
        "\
web-1  | [12:45:08 INF] Executed DbCommand (3ms) [Parameters=[@key_0='055a' (Size = 36)], CommandType='Text']
web-1  | SELECT \"a\".\"Id\", \"a\".\"UpdatedOn
\", \"a\".\"Version\"
web-1  | FROM \"Archive\" AS \"a\"
web-1  | WHERE \"a\".\"Key\" = @key_0
web-1  | [12:45:08 ERR] An unknown error occurred
",
        "\
SELECT \"a\".\"Id\", \"a\".\"UpdatedOn
\", \"a\".\"Version\"
FROM \"Archive\" AS \"a\"
WHERE \"a\".\"Key\" = '055a';
",
    );
}

#[test]
fn drizzle_error_after_a_time_and_a_level_in_brackets() {
    check(
        "\
2025-08-25T08:10:09.594Z [error]: Failed to clean up Failed query: delete from \"c\" where \"c\".\"at\" < $1
params: 1756109285329
Stack: Error: Failed query: delete from \"c\" where \"c\".\"at\" < $1
params: 1756109285329
    at NodePgPreparedQuery.queryWithCache (file:///app/session.js:42:15)
",
        "\
delete from \"c\" where \"c\".\"at\" < 1756109285329;
delete from \"c\" where \"c\".\"at\" < 1756109285329;
",
    );
}

#[test]
fn postgresql_value_with_a_line_break() {
    check(
        "\
2025-08-21 17:15:29.445 IST [20115] LOG:  execute <unnamed>: INSERT INTO t VALUES ($1, $2)
2025-08-21 17:15:29.445 IST [20115] DETAIL:  parameters: $1 = 'one
\tERROR: two', $2 = '3'
",
        "INSERT INTO t VALUES ('one\nERROR: two', '3');\n",
    );
}

#[test]
fn the_rest_of_the_log_is_left_out() {
    check("Server is running on http://localhost:3000\nGET /users/1 200 12ms\n", "");
}

#[test]
fn backslashes_for_mysql() {
    let log = "query: SELECT id FROM t WHERE path = ? -- PARAMETERS: [\"C:\\\\x\"]\n";
    assert_eq!(fillsql(&["--mysql"], log), "SELECT id FROM t WHERE path = 'C:\\\\x';\n");
}

#[test]
fn sqlalchemy_statements_whose_values_the_log_does_not_have() {
    check(
        "\
INFO sqlalchemy.engine.Engine SELECT a FROM t
WHERE b = ?
INFO sqlalchemy.engine.Engine COMMIT
INFO sqlalchemy.engine.Engine INSERT INTO t (a) VALUES (%(a)s)

Traceback (most recent call last):
sqlalchemy.exc.OperationalError: (sqlite3.OperationalError) no such table: u
[SQL: SELECT c[1]
FROM u]
(Background on this error at: https://sqlalche.me/e/20/e3q8)
",
        "\
-- fillsql: the log has no values for this statement, which needs 1
SELECT a FROM t
WHERE b = ?;
-- fillsql: the log does not show 1 of the values
-- fillsql: it changes data, so it is a comment until you have checked it
-- INSERT INTO t (a) VALUES (@a);
SELECT c[1]
FROM u;
",
    );
}

#[test]
fn a_line_of_another_program_inside_a_statement_gives_a_warning() {
    const NOTE: &str = "-- fillsql: is the statement complete? The log has other lines in the middle of it\n";
    let alchemy = "INFO sqlalchemy.engine.Engine";
    let logs = [
        ("(0.001) SELECT a\nFROM t\n", "WHERE b = 7; args=(7,); alias=default\n".to_string()),
        ("[debug] QUERY OK db=0.3ms\nSELECT a\nFROM t\n", "WHERE b = $1 [7]\n".to_string()),
        (&format!("{alchemy} SELECT a\nFROM t\n"), format!("WHERE b = ?\n{alchemy} [raw sql] (7,)\n")),
    ];
    for (start, end) in logs {
        check(&format!("{start}{end}"), "SELECT a\nFROM t\nWHERE b = 7;\n");
        for other in ["Listening on port 3000", "GET /users 200 12ms", "    at Query.run (/app/query.js:50:12)"] {
            let expected = format!("{NOTE}SELECT a\nFROM t\n{other}\nWHERE b = 7;\n");
            check(&format!("{start}{other}\n{end}"), &expected);
        }
    }
}

#[test]
fn a_named_window_is_part_of_the_statement() {
    let sql = "SELECT rank() OVER w\nFROM t\nWINDOW w AS (ORDER BY a)";
    check(&format!("(0.001) {sql}; args=(); alias=default\n"), &format!("{sql};\n"));
    check(&format!("Executing (default): {sql}\n"), &format!("{sql};\n"));
}
