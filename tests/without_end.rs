//! Statements and values that start in the log and whose end is not there. They must not take the rest of the log.

mod common;

use common::{check, fillsql};

/// More bytes than a statement can have, in few lines so that the tests are quick.
fn other_lines() -> String {
    let line = "one more line of something else ".repeat(100);
    format!("{line}\n").repeat(100)
}

#[test]
fn a_value_of_hibernate() {
    let other = other_lines();
    check(
        &format!(
            "\
Hibernate: select ?
binding parameter [1] as [VARCHAR] - [Ann
{other}Hibernate: select 2
"
        ),
        "\
-- fillsql: the log has no values for this statement, which needs 1
select ?;
select 2;
",
    );
}

#[test]
fn a_value_of_postgresql() {
    let other = other_lines();
    check(
        &format!(
            "\
LOG:  execute a: SELECT $1
DETAIL:  parameters: $1 = 'Ann
{other}LOG:  statement: SELECT 2
"
        ),
        "\
-- fillsql: the log has no values for this statement, which needs 1
SELECT $1;
SELECT 2;
",
    );
}

#[test]
fn a_statement_before_a_warning_of_node() {
    check(
        "\
Executing (default): SELECT \"parentId\" FROM \"comments\" WHERE \"id\" = 1;
(node:5196) UnhandledPromiseRejectionWarning: SequelizeHierarchyError: Parent does not exist
(Use `node --trace-warnings ...` to show where the warning was created)
query: DELETE FROM \"users\" WHERE \"id\" = $1 -- PARAMETERS: [1]
query: SELECT * FROM \"users\"
(node:5196) Warning: a promise was rejected
",
        "\
SELECT \"parentId\" FROM \"comments\" WHERE \"id\" = 1;
DELETE FROM \"users\" WHERE \"id\" = 1;
SELECT * FROM \"users\";
",
    );
}

#[test]
fn a_statement_before_other_lines() {
    let marks = ["(0.001) SELECT (", "[2024-01-27 09:12:50] doctrine.DEBUG: SELECT (", "Executing (default): SELECT ("];
    for mark in marks {
        let log = format!("{mark}\n{}", other_lines());
        let filled = fillsql(&[], &log);
        assert!(filled.starts_with("-- fillsql: is the statement complete?"), "no comment after {mark}");
        assert!(filled.len() < log.len(), "all the log is in the statement after {mark}");
    }
}
