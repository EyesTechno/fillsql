//! Statements that the program wrote in several lines, and what the log has after them.

mod common;

use common::check;

const STATEMENT: &str = "SELECT
        u.id,
        u.name || ' ' ||
          u.surname
        || '.' AS name,
        COALESCE(
          u.age,
          0
        )
      FROM users u
      WHERE u.id = 1";

#[test]
fn a_line_of_a_statement_does_not_need_to_look_like_sql() {
    for (before, after) in [
        ("  User Load (0.3ms)  ", "\n  ↳ app/models/user.rb:8\n"),
        ("[0.112ms] [rows:1] ", "\n2026/11/30 13:25:56 /app/main.go:22\n"),
        ("Executing (default): ", ";\n    at Query.run (/app/query.js:50:12)\n"),
        ("LoggerListener : Executing query  : ", "\nLoggerListener : Fetched result : +----+\n"),
        ("query: ", "\n    at Query.run (/app/query.js:50:12)\n"),
    ] {
        check(&format!("{before}{STATEMENT}{after}"), &format!("{STATEMENT};\n"));
    }
}

#[test]
fn a_statement_that_starts_in_the_next_line() {
    for before in ["  User Load (0.3ms)", "[0.112ms] [rows:1]", "query: ", "Error: Failed query:"] {
        check(&format!("{before}\n      {STATEMENT}\n"), &format!("{STATEMENT};\n"));
    }
    check(
        "query: \n  SELECT a\n  FROM t\n  WHERE b = $1\n -- PARAMETERS: [1]\n",
        "SELECT a\n  FROM t\n  WHERE b = 1;\n",
    );
    check("query:\n  users { name }\nparams: [1]\n", "");
}

#[test]
fn jooq_with_its_own_format() {
    let statement = |id: &str| format!("delete from \"a\"\nwhere (\n  \"a\".\"id\" = {id}\n  and \"b\" is null\n)");
    check(
        &format!(
            "10:42:09 DEBUG LoggerListener - Executing query          : \n{}\n\
             10:42:09 DEBUG LoggerListener - -> with bind values      : \n{}\n\
             10:42:09 DEBUG LoggerListener - Affected row(s)          : 1\n",
            statement("?"),
            statement("5")
        ),
        &format!("{};\n", statement("5")),
    );
}

#[test]
fn a_statement_that_ends_in_the_middle_says_so() {
    for end in ["SELECT", "SELECT a, b FROM t WHERE c >", "SELECT CASE WHEN a = 1 THEN"] {
        check(
            &format!("LOG:  statement: {end}\n"),
            &format!("-- fillsql: is the statement complete? It ends in the middle or has ... in it\n{end};\n"),
        );
    }
}
