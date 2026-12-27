//! What the server of PostgreSQL writes about a statement that failed or that has its plan in the log.

mod common;

use common::check;

const CHANGE_NOTE: &str = "-- fillsql: it changes data, so it is a comment until you have checked it";

#[test]
fn a_statement_that_failed() {
    check(
        "\
2026-02-03 08:22:55.501 UTC [40] ERROR:  division by zero
2026-02-03 08:22:55.501 UTC [40] CONTEXT:  unnamed portal with parameters: $1 = 'it''s
two', $2 = NULL
2026-02-03 08:22:55.501 UTC [40] STATEMENT:  SELECT a
	FROM t
	WHERE b = $1 AND c = 1 / $2
2026-02-03 08:22:55.502 UTC [40] ERROR:  relation \"t\" does not exist
2026-02-03 08:22:55.502 UTC [40] STATEMENT:  SELECT a FROM t WHERE data ? 'DETAIL:'
2026-02-03 08:22:55.503 UTC [40] ERROR:  duplicate key value violates unique constraint \"t_pkey\"
2026-02-03 08:22:55.503 UTC [40] DETAIL:  Key (id)=(1) already exists.
2026-02-03 08:22:55.503 UTC [40] STATEMENT:  INSERT INTO t (id) VALUES ($1)
2026-02-03 08:22:55.504 UTC [40] ERROR:  current transaction is aborted
2026-02-03 08:22:55.504 UTC [40] STATEMENT:  RELEASE SAVEPOINT s1
2026-02-03 08:22:55.505 UTC [40] LOG:  disconnection: session time: 0:00:00.013
",
        &format!(
            "\
SELECT a
FROM t
WHERE b = 'it''s
two' AND c = 1 / NULL;
SELECT a FROM t WHERE data ? 'DETAIL:';
-- fillsql: the log has no values for this statement, which needs 1
{CHANGE_NOTE}
-- INSERT INTO t (id) VALUES ($1);
"
        ),
    );
}

#[test]
fn a_statement_that_failed_and_was_in_the_log_already() {
    check(
        "\
2026-02-03 08:22:55.501 UTC [40] LOG:  statement: SELECT 1 / 0
2026-02-03 08:22:55.501 UTC [40] ERROR:  division by zero
2026-02-03 08:22:55.501 UTC [40] STATEMENT:  SELECT 1 / 0
2026-02-03 08:22:55.502 UTC [40] LOG:  execute <unnamed>: SELECT 1 / $1
2026-02-03 08:22:55.502 UTC [40] DETAIL:  parameters: $1 = '0'
2026-02-03 08:22:55.502 UTC [40] ERROR:  division by zero
2026-02-03 08:22:55.502 UTC [40] STATEMENT:  SELECT 1 / $1
2026-02-03 08:22:55.503 UTC [40] LOG:  statement: SELECT 1 / 0
",
        "SELECT 1 / 0;\nSELECT 1 / '0';\nSELECT 1 / 0;\n",
    );
}

#[test]
fn a_statement_that_had_to_wait_and_has_its_values_later() {
    check(
        "\
2026-02-03 08:22:55.501 UTC [40] LOG:  process 40 acquired ShareLock on transaction 3004 after 1358.323 ms
2026-02-03 08:22:55.501 UTC [40] CONTEXT:  while updating tuple (4816,34) in relation \"t\"
2026-02-03 08:22:55.501 UTC [40] STATEMENT:  UPDATE t
	SET a = $1
2026-02-03 08:22:55.501 UTC [40] LOG:  duration: 1358.657 ms  execute <unnamed>: UPDATE t
	SET a = $1
2026-02-03 08:22:55.501 UTC [40] DETAIL:  Parameters: $1 = 'x'
2026-02-03 08:22:55.502 UTC [40] ERROR:  relation \"u\" does not exist
2026-02-03 08:22:55.502 UTC [40] STATEMENT:  SELECT a FROM u WHERE b = $1
2026-02-03 08:22:55.503 UTC [40] LOG:  statement: SELECT 1
",
        "\
-- fillsql: this UPDATE has no WHERE, so it could change every row
UPDATE t
SET a = 'x';
-- fillsql: the log has no values for this statement, which needs 1
SELECT a FROM u WHERE b = $1;
SELECT 1;
",
    );
}

#[test]
fn a_statement_with_its_plan() {
    check(
        "\
2026-02-03 08:22:55.501 UTC [40] LOG:  duration: 0.052 ms  plan:
	Query Text: UPDATE t SET a = $1
	WHERE b = $2
	Query Parameters: $1 = 'x', $2 = '1'
	Update on t  (cost=0.15..8.17 rows=0 width=0) (actual rows=0.00 loops=1)
	  ->  Index Scan using t_pkey on t  (cost=0.15..8.17 rows=1 width=38)
	        Index Cond: (id = 1)
2026-02-03 08:22:55.502 UTC [40] LOG:  duration: 0.052 ms  plan:
	Query Text: SELECT a FROM t
	Seq Scan on t  (cost=0.00..1.01 rows=1 width=36)
2026-02-03 08:22:55.503 UTC [40] LOG:  duration: 0.060 ms  statement: SELECT a FROM t
",
        "UPDATE t SET a = 'x'\nWHERE b = '1';\nSELECT a FROM t;\n",
    );
}

#[test]
fn a_value_that_the_server_can_have_cut() {
    check(
        "\
2026-02-03 08:22:55.502 UTC [40] LOG:  execute <unnamed>: DELETE FROM t WHERE a = $1
2026-02-03 08:22:55.502 UTC [40] DETAIL:  parameters: $1 = 'abcdefgh...'
",
        &format!(
            "\
-- fillsql: are its values complete? One of them ends in ..., as the ones that the log cuts do
{CHANGE_NOTE}
-- DELETE FROM t WHERE a = 'abcdefgh...';
"
        ),
    );
}

#[test]
fn a_statement_that_failed_in_csv_and_json() {
    check(
        "2026-02-03 08:22:55.501 UTC,\"u\",\"d\",40,\"[local]\",6981b3df.28,3,\"SELECT\",2026-02-03 08:22:55 UTC,4/5,0,\
         ERROR,22012,\"division by zero\",,,,,\"unnamed portal with parameters: $1 = '0'\",\"SELECT 1 / $1\",,,\"\",\"client backend\",,0\n",
        "SELECT 1 / '0';\n",
    );
    check(
        "{\"timestamp\":\"2026-02-03 08:22:55.501 UTC\",\"pid\":40,\"error_severity\":\"ERROR\",\"state_code\":\"22012\",\
         \"message\":\"division by zero\",\"statement\":\"SELECT 1 / 0\",\"backend_type\":\"client backend\"}\n",
        "SELECT 1 / 0;\n",
    );
}

#[test]
fn a_statement_before_the_lines_of_another_program() {
    check(
        "\
2026-02-03 08:22:55.501 UTC [40] STATEMENT:  SELECT a
	FROM t
GET /users 500 12ms
2026-02-03 08:22:55.502 UTC [40] LOG:  execute <unnamed>: SELECT a
	FROM u WHERE b = $1
GET /users 200 12ms
2026-02-03 08:22:55.502 UTC [40] DETAIL:  parameters: $1 = 'x'
",
        "SELECT a\nFROM t;\nSELECT a\nFROM u WHERE b = 'x';\n",
    );
}

#[test]
fn a_statement_that_was_pasted_without_its_tabs() {
    check(
        "\
2026-02-03 08:22:55.501 UTC [40] LOG:  statement: SELECT a,
b
FROM t
WHERE c IN (
1)
GET /users 200 12ms
",
        "\
-- fillsql: is the statement complete? The log has other lines in the middle of it
SELECT a,
b
FROM t
WHERE c IN (
1);
",
    );
}
