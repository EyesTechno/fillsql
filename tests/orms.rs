//! The logs of Ecto, EclipseLink, MikroORM and peewee.

mod common;

use common::check;

const CHANGE_NOTE: &str = "-- fillsql: it changes data, so it is a comment until you have checked it";

#[test]
fn ecto() {
    check(
        r#"14:59:35.217 request_id=GKqN [debug] QUERY OK source="t" db=0.4ms idle=1774.0ms
SELECT t0."a [b" FROM "t" AS t0 WHERE (t0."b" = $1) AND (t0."c" = ANY($2)) LIMIT $3 ["it's \"x\"", ["a", "b"], 1]
↳ MyApp.Users.get/1, at: lib/my_app/users.ex:29
14:59:35.218 [debug] QUERY ERROR source="t" db=5.1ms

INSERT INTO "t" ("a","b","c","d","e") VALUES ($1,$2,$3,$4,$5) [~U[2025-11-14 13:15:37.007177Z], <<131, 97>>, nil, Decimal.new("1.50"), ~D[2025-11-14]]
[debug] QUERY OK db=0.4ms idle=1682.4ms
begin []
[debug] QUERY OK db=0.3ms
SELECT 1 FROM t []
[debug] QUERY OK db=0.3ms
SELECT a
FROM t
WHERE b = $1
 [4]
[debug] QUERY OK db=0.3ms
SELECT [a] FROM [t] WHERE ([b] = @1) AND ([c] = @2) [5, "x"]
"#,
        r#"SELECT t0."a [b" FROM "t" AS t0 WHERE (t0."b" = 'it''s "x"') AND (t0."c" = ANY('{"a","b"}')) LIMIT 1;
INSERT INTO "t" ("a","b","c","d","e") VALUES ('2025-11-14 13:15:37.007177Z','\x8361',NULL,1.50,'2025-11-14');
SELECT 1 FROM t;
SELECT a
FROM t
WHERE b = 4;
SELECT [a] FROM [t] WHERE ([b] = 5) AND ([c] = 'x');
"#,
    );
}

#[test]
fn ecto_with_values_that_it_could_not_print() {
    check(
        "\
[debug] QUERY OK source=\"t\" db=0.8ms
SELECT a FROM t WHERE b = ANY($1) [[%App.Name{first: \"Foo\", last: \"Bar\"}, 1]]
[debug] QUERY OK source=\"t\" db=0.8ms
SELECT [a] FROM [t] WHERE [b] = @1 [#Inspect.Error<
[debug] QUERY OK source=\"t\" db=0.8ms
UPDATE \"t\" SET \"a\" = $1 WHERE (\"id\" = $2) [#Inspect.Error<
  got FunctionClauseError with message:
",
        &format!(
            "-- fillsql: the log does not show 1 of the values\nSELECT a FROM t WHERE b = ANY(?);\n\
             -- fillsql: the log does not show 1 of the values\nSELECT [a] FROM [t] WHERE [b] = ?;\n\
             -- fillsql: the log does not show 2 of the values\n{CHANGE_NOTE}\n\
             -- UPDATE \"t\" SET \"a\" = ? WHERE (\"id\" = ?);\n"
        ),
    );
}

#[test]
fn the_error_of_ecto_without_the_lines_of_the_program() {
    check(
        "\
** (Postgrex.Error) ERROR 42703 (undefined_column) column b does not exist

    query: SELECT a FROM t WHERE b = 1
  (ecto_sql 3.13.2) lib/ecto/adapters/sql.ex:1098: Ecto.Adapters.SQL.raise_sql_call_error/1
    app.exs:99: Main.main/0
",
        "SELECT a FROM t WHERE b = 1;\n",
    );
}

#[test]
fn eclipselink() {
    check(
        "\
[EL Fine]: sql: Connection(526833889)--DELETE FROM t WHERE a = ?
        bind => [1]
[EL Fine]: sql: 2025.09.10 15:50:20.600--ServerSession(-267816401)--Connection(839789395)--DROP TABLE t CASCADE
[EL Fine]: sql: 2025.09.10 15:50:20.630--ClientSession(-624557386)--Connection(839789395)--UPDATE t SET a = a + ? WHERE b = ?
        bind => [50, O'Brien]
[EL Fine]: 2010-09-10 15:50:20.637--ClientSession(1)--Connection(2)--Thread(Thread[main,5,main])--INSERT INTO t (a, b) VALUES (?, ?)
\tbind => [1, null]
\tbind => [2, x, y]
[EL Finest]: query: 2025.09.10 15:50:20.639--ClientSession(1)--Execute query ValueReadQuery(sql=\"SELECT NOW()\")
[EL Fine]: sql: 2025.09.10 15:50:20.640--ClientSession(1)--Connection(2)--SELECT NOW()
[EL Fine]: sql: VALUES(1)
**** The next test ****
[EL Warning]: 2025.09.10 15:50:20.698--UnitOfWork(1829996035)--Exception [EclipseLink-4002]
",
        &format!(
            "\
DELETE FROM t WHERE a = 1;
DROP TABLE t CASCADE;
UPDATE t SET a = a + 50 WHERE b = 'O''Brien';
INSERT INTO t (a, b) VALUES (1, NULL);
-- fillsql: not filled, because it has 2 places and the log has 3 values
{CHANGE_NOTE}
-- INSERT INTO t (a, b) VALUES (?, ?);
SELECT NOW();
"
        ),
    );
}

#[test]
fn eclipselink_that_hides_the_values_or_has_a_statement_cut_in_lines() {
    check(
        "\
[EL Fine]: sql: 2025.09.10 15:50:20.633--ClientSession(1)--Connection(2)--SELECT a FROM t WHERE b = ?
        bind => [1 parameter bound]
[EL Fine]: sql: 2025.09.10 15:50:20.634--ClientSession(1)--Connection(2)--SELECT a, FIR
STNAME FROM t WHERE b = ?
        bind => [1]
",
        "\
-- fillsql: the log does not show 1 of the values
SELECT a FROM t WHERE b = ?;
-- fillsql: is the statement complete? The log has other lines in the middle of it
-- fillsql: not filled, because it has 0 places and the log has 1 values
SELECT a, FIR;
",
    );
}

#[test]
fn mikro_orm() {
    check(
        "\
[query] begin
[query] update `t` set `a` = 'it''s [took 1 ms]' where `id` in (1, 2) [took 1 ms, 2 rows affected]
[query] select `t0`.* from `t` as `t0` where `t0`.`id` = ? limit ? [took 0 ms, 1 result]
[query] commit
",
        "\
update `t` set `a` = 'it''s [took 1 ms]' where `id` in (1, 2);
-- fillsql: the log has no values for this statement, which needs 2
select `t0`.* from `t` as `t0` where `t0`.`id` = ? limit ?;
",
    );
}

#[test]
fn peewee() {
    check(
        r#"2025-10-12 01:06:43,529 - peewee - DEBUG - ('BEGIN', None)
2025-10-12 01:06:43,530 - peewee - DEBUG - ('SELECT "t1"."id" FROM "t" AS "t1" WHERE ("t1"."a" = ?) LIMIT ?', ["it's", 1])
DEBUG:peewee:('CREATE TABLE IF NOT EXISTS "t" ("id" INTEGER NOT NULL PRIMARY KEY)', [])
('DELETE FROM "t" WHERE ("a" LIKE %s)', ['a%'])
10/08/2023 21:45:11|DEBUG   |peewee     |('SELECT "t1"."a" FROM "t" AS "t1" LIMIT ? OFFSET ?', [50, 0])|
    cursor.execute("SELECT a FROM t WHERE b = ?", ("x",))
"#,
        r#"SELECT "t1"."id" FROM "t" AS "t1" WHERE ("t1"."a" = 'it''s') LIMIT 1;
CREATE TABLE IF NOT EXISTS "t" ("id" INTEGER NOT NULL PRIMARY KEY);
DELETE FROM "t" WHERE ("a" LIKE 'a%');
SELECT "t1"."a" FROM "t" AS "t1" LIMIT 50 OFFSET 0;
"#,
    );
}
