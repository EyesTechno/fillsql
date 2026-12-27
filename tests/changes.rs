//! A statement that changes data and can have lost a part, such as its `WHERE`, is printed as a comment.

mod common;

use common::{check, fillsql};

const INTERRUPTED: &str = "-- fillsql: is the statement complete? The log has other lines in the middle of it\n";
const MIXED: &str = "-- fillsql: are these its values? The log has two statements before them\n";
const COMMENT: &str = "-- fillsql: it changes data, so it is a comment until you have checked it\n";

#[track_caller]
fn check_comment(log: &str, reason: &str, sql: &str) {
    check(log, &format!("{reason}{COMMENT}-- {sql};\n"));
}

#[test]
fn a_where_after_a_line_of_something_else() {
    check_comment(
        "\
10:00 DEBUG c.e.M.del - ==>  Preparing: DELETE FROM t
10:00 INFO something else
WHERE a = ?
10:00 DEBUG c.e.M.del - ==> Parameters: 5(Integer)
",
        &format!("{INTERRUPTED}-- fillsql: not filled, because it has 0 places and the log has 1 values\n"),
        "DELETE FROM t",
    );
}

#[test]
fn a_line_of_something_else_in_a_statement_of_entity_framework() {
    let header = "Executed DbCommand (3ms) [Parameters=[@p0='42'], CommandType='Text', CommandTimeout='30']\n";
    let sql = "DELETE FROM \"Users\"\nWHERE \"Id\" = ";
    let expected = "DELETE FROM \"Users\"\n-- WHERE \"Id\" = 42\n-- Worker finished 3 jobs";
    check_comment(&format!("{header}{sql}@p0\nWorker finished 3 jobs\n"), INTERRUPTED, expected);
    // A log can have the name of the program before the time.
    let entry = "[Kavita] [2026-03-10 01:04:36.629 +01:00  1] [Fatal] API.Program An error occurred\n";
    check(&format!("{header}{sql}@p0\n{entry}"), &format!("{sql}42;\n"));
}

#[test]
fn a_migration_of_entity_framework_has_several_statements() {
    let header = "Executed DbCommand (3ms) [Parameters=[], CommandType='Text', CommandTimeout='30']\n";
    for sql in [
        "IF OBJECT_ID(N'[a]') IS NULL\nBEGIN\n    CREATE TABLE [a] (\n        [b] int NOT NULL\n    );\nEND;\n",
        "PRAGMA foreign_keys = 0;\nDROP TABLE \"a\";\nPRAGMA foreign_keys = 1;\n",
    ] {
        check(&format!("{header}{sql}"), sql);
    }
}

#[test]
fn a_sum_at_the_end_is_not_the_time_of_the_logger() {
    let sql = "UPDATE t SET a = 1 WHERE b = c +1";
    check(&format!("Executing (default): {sql}\n"), &format!("{sql};\n"));
    check(&format!("  knex:query {sql} undefined +2ms\n  knex:bindings [] undefined +0ms\n"), &format!("{sql};\n"));
    check(&format!("  knex:query {sql}\n  knex:bindings []\n"), &format!("{sql};\n"));
}

#[test]
fn a_value_never_goes_into_a_text_with_an_escaped_quote() {
    let sql = r"DELETE FROM t WHERE a = 'it\'s ?' AND b = ? AND c = 'x'";
    let expected = r"DELETE FROM t WHERE a = 'it\'s ?' AND b = 7 AND c = 'x';";
    check(&format!("==>  Preparing: {sql}\n==> Parameters: 7(Integer)\n"), &format!("{expected}\n"));
}

#[test]
fn a_value_that_the_log_only_describes() {
    let logger = "18:36:00.992 TRACE [main] o.h.orm.jdbc.bind : binding parameter";
    let hibernate = |binding: &str| {
        format!("18:36:00.991 DEBUG [main] org.hibernate.SQL : delete from t where a=?\n{logger} {binding}\n")
    };
    let missing = "-- fillsql: the log does not show 1 of the values\n";
    for binding in [
        "[1] as [OTHER] - [com.shop.Order$Item@4233641c]",
        "(1:JSON) <- [[com.shop.Item@4233641c, com.shop.Item@3b39b1d1]]",
        "(1:TINYINT) <- [ACTIVE]",
        "(1:ARRAY) <- [[1, 2]]",
    ] {
        check_comment(&hibernate(binding), missing, "delete from t where a=?");
    }
    let rails = "  Item Delete (0.3ms)  DELETE FROM t WHERE a = $1  [[\"a\", {\"b\"=>1}]]\n";
    check_comment(rails, missing, "DELETE FROM t WHERE a = ?");
}

#[test]
fn half_of_a_where() {
    let start = "10:00 DEBUG c.e.M.del - ==>  Preparing: DELETE FROM t WHERE a = ?\n10:00 INFO something else\n";
    let values = "10:00 DEBUG c.e.M.del - ==> Parameters: 5(Integer)\n";
    for rest in ["AND b = 2", "and b = 2", "  LIMIT 1", "or c in (select 1)"] {
        check_comment(&format!("{start}{rest}\n{values}"), INTERRUPTED, "DELETE FROM t WHERE a = 5");
    }
    check(&format!("{start}{values}"), "DELETE FROM t WHERE a = 5;\n");
}

#[test]
fn the_rest_of_a_statement_that_has_already_ended() {
    let other = "10:00:00 INFO something else\n";
    for start in [
        "query: UPDATE t SET a = 1 WHERE b = 1\n",
        "Hibernate: UPDATE t SET a = 1 WHERE b = 1\n",
        "  User Update All (0.3ms)  UPDATE t SET a = 1 WHERE b = 1\n",
        "Executed DbCommand (1ms) [Parameters=[@p0='1'], CommandType='Text']\nUPDATE t SET a = @p0 WHERE b = 1\n",
        "10:00:00 UTC [7] LOG:  execute S_1: UPDATE t SET a = 1 WHERE b = 1\n",
    ] {
        check_comment(&format!("{start}{other}AND c = 2\n"), INTERRUPTED, "UPDATE t SET a = 1 WHERE b = 1");
        check(&format!("{start}{other}"), "UPDATE t SET a = 1 WHERE b = 1;\n");
    }
}

#[test]
fn a_sentence_is_not_the_rest_of_a_statement() {
    let start = "query: DELETE FROM t WHERE a = 1\n10:00:00 INFO something else\n";
    check(&format!("{start}And then it stops.\n"), "DELETE FROM t WHERE a = 1;\n");
    check_comment(&format!("{start}And b = 2\n"), INTERRUPTED, "DELETE FROM t WHERE a = 1");
}

#[test]
fn a_statement_goes_on_in_the_next_lines() {
    let expected = "DELETE FROM t\nWHERE level = 'ERROR'\nAND b = 5;\n";
    let sql = "DELETE FROM t\nWHERE level = 'ERROR'\nAND b =";
    check(&format!("DEBUG ==>  Preparing: {sql} ?\nDEBUG ==> Parameters: 5(Integer)\n"), expected);
    check(&format!("  Old Load (0.3ms)  {sql} $1  [[\"b\", 5]]\n"), expected);
    check(&format!("  Old Load (0.3ms)  {sql} 5\n  ↳ app/models/old.rb:5\n"), expected);
    check(&format!("query: {sql} $1 -- PARAMETERS: [5]\n"), expected);
}

#[test]
fn a_line_that_the_logger_cut() {
    let note =
        "-- fillsql: is the statement complete? Its line is as long as the longest one that some loggers write\n";
    let start = "query: DELETE FROM t WHERE a = 1";
    let line = |length: usize| format!("{start}{}\n", "0".repeat(length - start.len()));
    let sql = |length: usize| line(length)["query: ".len()..length].to_string();
    check_comment(&line(2048), note, &sql(2048));
    check(&line(2000), &format!("{};\n", sql(2000)));
}

#[test]
fn a_statement_that_ends_in_the_middle() {
    let note = "-- fillsql: is the statement complete? It ends in the middle or has ... in it\n";
    for sql in ["DELETE FROM t WHERE a IN (1, 2", "DELETE FROM t WHERE", "UPDATE t SET ... WHERE a = 1"] {
        check_comment(&format!("query: {sql}\n"), note, sql);
    }
    check_comment("{ query: 'DELETE FROM t'... 90 more characters }\n", note, "DELETE FROM t ...");
}

#[test]
fn the_log_ends_in_the_middle_of_a_line() {
    let note = "-- fillsql: is the statement complete? The log does not have the end of one of its lines\n";
    check_comment("query: DELETE FROM t WHERE a = 1", note, "DELETE FROM t WHERE a = 1");
    check("query: DELETE FROM t WHERE a = 1\n", "DELETE FROM t WHERE a = 1;\n");
    check("query: DELETE FROM t WHERE a = $1 -- PARAMETERS: [1]", "DELETE FROM t WHERE a = 1;\n");
}

#[test]
fn a_whole_change_without_where() {
    let expected = "-- fillsql: this DELETE has no WHERE, so it could change every row\nDELETE FROM t;\n";
    check("query: DELETE FROM t\n", expected);
    check("10:00 DEBUG M - ==>  Preparing: DELETE FROM t\n10:00 DEBUG M - ==> Parameters: \n", expected);
}

#[test]
fn values_that_can_be_of_another_statement() {
    let mixed = "\
==>  Preparing: DELETE FROM a WHERE id = ?
==>  Preparing: DELETE FROM b WHERE id = ?
==> Parameters: 1(Integer)
";
    let without_values = format!(
        "-- fillsql: the log has no values for this statement, which needs 1\n{COMMENT}-- DELETE FROM a WHERE id = ?;\n"
    );
    check(mixed, &format!("{without_values}{MIXED}{COMMENT}-- DELETE FROM b WHERE id = 1;\n"));
    let console = "\
Hibernate: DELETE FROM a WHERE id = ?
Hibernate: DELETE FROM b WHERE id = ?
TRACE [exec-1] o.h.t.d.s.BasicBinder : binding parameter [1] as [BIGINT] - [1]
";
    check(console, &format!("{without_values}{MIXED}{COMMENT}-- DELETE FROM b WHERE id = 1;\n"));
    let two_threads = "\
Hibernate: DELETE FROM a WHERE id = ? AND b = ?
TRACE [exec-1] o.h.t.d.s.BasicBinder : binding parameter [1] as [BIGINT] - [1]
TRACE [exec-2] o.h.t.d.s.BasicBinder : binding parameter [2] as [BIGINT] - [2]
";
    check_comment(two_threads, MIXED, "DELETE FROM a WHERE id = 1 AND b = 2");
    let other_thread = "\
10:00 DEBUG [exec-1] M : ==>  Preparing: DELETE FROM a WHERE id = ?
10:00 DEBUG [exec-2] M : ==> Parameters: 1(Integer)
";
    check_comment(other_thread, MIXED, "DELETE FROM a WHERE id = 1");
    let engine = "INFO sqlalchemy.engine.Engine";
    check(
        &format!("{engine} DELETE FROM a WHERE id = ?\n{engine} DELETE FROM b WHERE id = ?\n{engine} [raw sql] (1,)\n"),
        &format!("{without_values}{MIXED}{COMMENT}-- DELETE FROM b WHERE id = 1;\n"),
    );
    for (query, values) in [("  knex:query ", "  knex:bindings "), ("Query: ", "Params: ")] {
        check(
            &format!("{query}DELETE FROM a WHERE id = ?\n{query}DELETE FROM b WHERE id = ?\n{values}[1]\n"),
            &format!("{without_values}{MIXED}{COMMENT}-- DELETE FROM b WHERE id = 1;\n"),
        );
    }
}

/// What two programs write at the same time, each line with the name of its program.
fn two_programs(first: &str, second: &str) -> String {
    let lines = first.lines().zip(second.lines());
    lines.map(|(first, second)| format!("web-1  | {first}\njob-1  | {second}\n")).collect()
}

#[test]
fn a_statement_never_takes_the_lines_of_another_program() {
    let engine = "INFO sqlalchemy.engine.Engine";
    for (before, values_of_a, values_of_b) in [
        ("==>  Preparing: ", "\n==> Parameters: 1(Integer)", "\n==> Parameters: 2(Integer)"),
        ("Hibernate: ", "\nbinding parameter [1] as [BIGINT] - [1]", "\nbinding parameter [1] as [BIGINT] - [2]"),
        (&format!("{engine} "), &format!("\n{engine} [raw sql] (1,)"), &format!("\n{engine} [raw sql] (2,)")),
        ("[debug] QUERY OK db=0.4ms\n", " [1]", " [2]"),
        ("  Old Load (0.3ms)  ", "  [[\"id\", 1]]", "  [[\"id\", 2]]"),
    ] {
        let statement = |table: &str, values: &str| format!("{before}DELETE FROM {table}\nWHERE id = ?{values}");
        check(
            &two_programs(&statement("a", values_of_a), &statement("b", values_of_b)),
            "DELETE FROM a\nWHERE id = 1;\nDELETE FROM b\nWHERE id = 2;\n",
        );
    }
}

#[test]
fn the_json_of_two_programs() {
    let object = |message: &str| format!("{{\"level\":\"debug\",\"message\":\"{message}\"}}");
    let lines = |table: &str, id: u8| {
        let statement = format!("==>  Preparing: DELETE FROM {table} WHERE id = ?");
        format!("{}\n{}", object(&statement), object(&format!("==> Parameters: {id}(Integer)")))
    };
    check(&two_programs(&lines("a", 1), &lines("b", 2)), "DELETE FROM a WHERE id = 1;\nDELETE FROM b WHERE id = 2;\n");
}

#[test]
fn two_loggers_that_write_the_same_statement() {
    let statement = "INFO sqlalchemy.engine.Engine DELETE FROM t\nWHERE id = ?\n";
    let values = "INFO sqlalchemy.engine.Engine (1,)\n";
    check(&format!("{statement}{statement}{values}{values}"), "DELETE FROM t\nWHERE id = 1;\n");
}

#[test]
fn the_statements_after_a_change_that_waits_keep_their_order() {
    let log = "query: DELETE FROM t WHERE a = 1\nquery: SELECT 1\nquery: SELECT 2\n";
    check(log, "DELETE FROM t WHERE a = 1;\nSELECT 1;\nSELECT 2;\n");
}

#[test]
fn a_select_is_never_a_comment() {
    let note = "-- fillsql: not filled, because it has 2 places and the log has 1 values\n";
    let log = "query: SELECT a FROM t WHERE b = ? AND c = ? FOR UPDATE -- PARAMETERS: [1]\n";
    assert_eq!(fillsql(&[], log), format!("{note}SELECT a FROM t WHERE b = ? AND c = ? FOR UPDATE;\n"));
}
