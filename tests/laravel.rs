//! What PHP prints of `DB::getQueryLog()`. The logs are the output of Laravel 13.

mod common;

use common::check;

/// The same two statements are in all the forms.
const FILLED: &str = "\
insert into \"users\" (\"id\", \"name\", \"note\", \"paid\", \"born\") values (7, 'O''Brien \"Bo\"', 'one
two ? \\', TRUE, NULL);
select * from \"users\" where \"name\" = ' => ' and \"born\" < '2024-01-02 03:04:05';
";

#[test]
fn dump() {
    check(
        r#"array:2 [ // routes/web.php:21
  0 => array:4 [
    "query" => "insert into "users" ("id", "name", "note", "paid", "born") values (?, ?, ?, ?, ?)"
    "bindings" => array:5 [
      0 => 7
      1 => "O'Brien "Bo""
      2 => """
        one\n
        two ? \
        """
      3 => true
      4 => null
    ]
    "time" => 0.13
    "readWriteType" => "write"
  ]
  1 => array:4 [
    "query" => "select * from "users" where "name" = ? and "born" < ?"
    "bindings" => array:2 [
      0 => " => "
      1 => Illuminate\Support\Carbon @1704164645 {#14
        #locale: null
        date: 2024-01-02 03:04:05.0 UTC (+00:00)
      }
    ]
    "time" => 0.04
    "readWriteType" => "write"
  ]
]
"#,
        FILLED,
    );
}

const PRINT_R: &str = r#"Array
(
    [0] => Array
        (
            [query] => insert into "users" ("id", "name", "note", "paid", "born") values (?, ?, ?, ?, ?)
            [bindings] => Array
                (
                    [0] => 7
                    [1] => O'Brien "Bo"
                    [2] => one
two ? \
                    [3] => 1
                    [4] =>
                )

            [time] => 0.11
        )

    [1] => Array
        (
            [query] => select * from "users" where "name" = ? and "born" < ?
            [bindings] => Array
                (
                    [0] => [a] => b
                    [1] => DateTime Object
                        (
                            [date] => 2024-01-02 03:04:05.000000
                            [timezone_type] => 3
                            [timezone] => UTC
                        )

                )

            [time] => 0.04
        )

)
"#;

#[test]
fn print_r() {
    check(
        PRINT_R,
        "\
-- fillsql: the log does not show 1 of the values
-- fillsql: it changes data, so it is a comment until you have checked it
-- insert into \"users\" (\"id\", \"name\", \"note\", \"paid\", \"born\") values (7, 'O''Brien \"Bo\"', 'one
-- two ? \\', 1, ?);
select * from \"users\" where \"name\" = '[a] => b' and \"born\" < '2024-01-02 03:04:05';
",
    );
}

const VAR_DUMP: &str = r#"array(2) {
  [0]=>
  array(4) {
    ["query"]=>
    string(80) "insert into "users" ("id", "name", "note", "paid", "born") values (?, ?, ?, ?, ?)"
    ["bindings"]=>
    array(5) {
      [0]=>
      int(7)
      [1]=>
      string(12) "O'Brien "Bo""
      [2]=>
      string(11) "one
two ? \"
      [3]=>
      bool(true)
      [4]=>
      NULL
    }
    ["time"]=>
    float(0.08)
  }
  [1]=>
  array(4) {
    ["query"]=>
    string(53) "select * from "users" where "name" = ? and "born" < ?"
    ["bindings"]=>
    array(2) {
      [0]=>
      string(4) " => "
      [1]=>
      object(DateTime)#14 (3) {
        ["date"]=>
        string(26) "2024-01-02 03:04:05.000000"
        ["timezone_type"]=>
        int(3)
        ["timezone"]=>
        string(3) "UTC"
      }
    }
    ["time"]=>
    float(0.03)
  }
}
"#;

#[test]
fn var_dump() {
    check(VAR_DUMP, FILLED);
}

#[test]
fn var_export_in_the_log_of_laravel() {
    check(
        r#"[2024-01-27 09:12:50] local.INFO: array (
  0 =>
  array (
    'query' => 'insert into "users" ("id", "name", "note", "paid", "born") values (?, ?, ?, ?, ?)',
    'bindings' =>
    array (
      0 => 7,
      1 => 'O\'Brien "Bo"',
      2 => 'one
two ? \\',
      3 => true,
      4 => NULL,
    ),
    'time' => 0.08,
  ),
  1 =>
  array (
    'query' => 'select * from "users" where "name" = ? and "born" < ?',
    'bindings' =>
    array (
      0 => ' => ',
      1 =>
      \DateTime::__set_state(array(
         'date' => '2024-01-02 03:04:05.000000',
         'timezone_type' => 3,
         'timezone' => 'UTC',
      )),
    ),
    'time' => 0.08,
  ),
)
"#,
        FILLED,
    );
}

#[test]
fn json_in_one_line_or_in_several() {
    let insert = r#"{"query":"insert into \"users\" (\"id\", \"name\", \"note\", \"paid\", \"born\") values (?, ?, ?, ?, ?)","bindings":[7,"O'Brien \"Bo\"","one\ntwo ? \\",true,null],"time":0.08}"#;
    let select = r#"{"query":"select * from \"users\" where \"name\" = ? and \"born\" < ?","bindings":[" => ",{"date":"2024-01-02 03:04:05.000000","timezone_type":3,"timezone":"UTC"}],"time":0.03}"#;
    check(&format!("[{insert},{select}]\n"), FILLED);
    check(&format!("[2024-01-27 09:12:50] local.INFO: queries [{insert},{select}] \n"), FILLED);
    let in_lines =
        |entry: &str| entry.replace("\",\"", "\",\n        \"").replace("{\"", "{\n    \"").replace('}', "\n}");
    check(&format!("[\n{},\n{}\n]\n", in_lines(insert), in_lines(select)), FILLED);
}

#[test]
fn the_dump_of_a_query_that_has_not_run() {
    let expected = "select * from \"users\" where \"id\" = 7;\n";
    check("1 \"select * from \"users\" where \"id\" = ?\"\n2 array:1 [\n  0 => 7\n]\n", expected);
    check("\"select * from \"users\" where \"id\" = ?\" // app/Users.php:9\narray:1 [\n  0 => 7\n]\n", expected);
    check("\"select 1\"\n\"other text\"\n", "");
}

#[test]
fn the_raw_query_log() {
    check(
        "\
array:2 [
  0 => array:2 [
    \"raw_query\" => \"select * from \"users\" where \"name\" = 'it''s ?'\"
    \"time\" => 0.17
  ]
  1 => array:2 [
    \"raw_query\" => \"\"\"
      update \"users\" set \"note\" = 'one\\n
      two'
      \"\"\"
    \"time\" => 0.17
  ]
]
",
        "\
select * from \"users\" where \"name\" = 'it''s ?';
-- fillsql: this UPDATE has no WHERE, so it could change every row
update \"users\" set \"note\" = 'one\ntwo';
",
    );
}

#[test]
fn what_the_page_of_dd_shows_closed() {
    check(
        "\
array:3 [▼
  0 => array:3 [▼
    \"query\" => \"select * from `users` where `a` = ? and `b` = ?\"
    \"bindings\" => array:2 [▼
      0 => \"the start of a long text ▶\"
      1 => \"all of it ◀\"
    ]
    \"time\" => 0.17
  ]
  1 => array:3 [▼
    \"query\" => \"select * from `users` where `a` = ?\"
    \"bindings\" => array:1 [▶]
    \"time\" => 0.17
  ]
  2 => array:3 [▼
    \"query\" => \"delete from `users` ▶\"
    \"bindings\" => []
    \"time\" => 0.17
  ]
]
",
        "\
-- fillsql: the log does not show 1 of the values
select * from `users` where `a` = ? and `b` = 'all of it';
-- fillsql: the log has no values for this statement, which needs 1
select * from `users` where `a` = ?;
-- fillsql: is the statement complete? It ends in the middle or has ... in it
-- fillsql: it changes data, so it is a comment until you have checked it
-- delete from `users` ...;
",
    );
}

#[test]
fn bytes_that_the_dump_does_not_have() {
    check(
        "\
\"query\" => \"select * from \"users\" where \"key\" = ?\"
\"bindings\" => array:1 [
  0 => b\"ÿ\\x00a\"
]
",
        "-- fillsql: the log does not show 1 of the values\nselect * from \"users\" where \"key\" = ?;\n",
    );
}

#[test]
fn a_text_without_its_end_does_not_hide_the_rest_of_the_log() {
    let line = "one more line of something else ".repeat(100);
    let other = format!("{line}\n").repeat(100);
    check(&format!("\"query\" => \"select 1\n{other}\"query\" => \"select 2\"\n\"bindings\" => []\n"), "select 2;\n");
}

#[test]
fn a_listener_that_writes_the_time_too() {
    check(
        r#"[2024-01-27 09:12:50] local.DEBUG: select * from `users` where `id` = ? {"bindings":["1"],"time":2.84}
[2024-01-27 09:12:50] local.INFO: select * from "pools" where "id" = ? [["a b"],2.93]
[2024-01-27 09:12:50] local.INFO: select * from "pools" where "id" = ? and "size" > ? [["a b",5],0.4]
[2024-01-27 09:12:50] local.DEBUG: Query {"time_ms":0.81,"sql":"select * from assets where path = ?","bindings":["x"]}
[2024-01-27 09:12:50] local.DEBUG: SQL {"time":"4.95 ms","sql":"select * from `users` where `id` = 416 limit 1"} []
"#,
        "\
select * from `users` where `id` = '1';
select * from \"pools\" where \"id\" = 'a b';
select * from \"pools\" where \"id\" = 'a b' and \"size\" > 5;
select * from assets where path = 'x';
select * from `users` where `id` = 416 limit 1;
",
    );
}

const UNQUOTED: &str =
    "-- fillsql: are its texts right? The log has them without quotes, so it does not say where each one ends\n";
const COMMENT: &str = "-- fillsql: it changes data, so it is a comment until you have checked it\n";

#[test]
fn an_error_with_its_values() {
    let error = "SQLSTATE[HY000]: General error: 1 no such table: users";
    let filled =
        format!("{UNQUOTED}select * from \"users\" where \"name\" = 'O''Brien (Bo)' and \"id\" = 7 limit 1;\n");
    let sql = "select * from \"users\" where \"name\" = O'Brien (Bo) and \"id\" = 7 limit 1";
    let connection = "Connection: mysql, Host: 127.0.0.1, Port: 3306, Database: shop";
    check(&format!("{error} (SQL: {sql})\n"), &filled);
    check(&format!("{error} ({connection}, SQL: {sql})\n"), &filled);
    let json = sql.replace('"', "\\\"");
    check(
        &format!("{{\"exception\":\"[object] ({error} (SQL: {json}) at /app/Connection.php:825)\n[stacktrace]\n"),
        &filled,
    );
    check(
        &format!(
            "[2024-01-27 09:12:50] local.ERROR: {error} (SQL: select 1 where \"a\" in (1, 2)) {{\"exception\":\"\n"
        ),
        "select 1 where \"a\" in (1, 2);\n",
    );
}

#[test]
fn an_error_of_a_change() {
    check(
        "(SQL: insert into \"users\" (\"name\", \"note\", \"paid\") values (Bo, ?, 1))\n",
        &format!(
            "{UNQUOTED}-- fillsql: the log does not show 1 of the values\n{COMMENT}\
             -- insert into \"users\" (\"name\", \"note\", \"paid\") values ('Bo', ?, 1);\n"
        ),
    );
    check(
        "(SQL: insert into \"users\" (\"name\", \"paid\") values (Bo, Al, 1))\n",
        &format!("{UNQUOTED}{COMMENT}-- insert into \"users\" (\"name\", \"paid\") values (Bo, Al, 1);\n"),
    );
    check(
        "(SQL: update \"users\" set \"note\" = hi :), \"paid\" = 1 where \"id\" = 5)\n",
        &format!("{UNQUOTED}{COMMENT}-- update \"users\" set \"note\" = 'hi :)', \"paid\" = 1 where \"id\" = 5;\n"),
    );
    check("(SQL: delete from \"users\" where \"id\" = 5)\n", "delete from \"users\" where \"id\" = 5;\n");
}

#[test]
fn an_error_that_hides_the_values() {
    check(
        "(Connection: mysql, Host: 127.0.0.1, Port: 3306, Database: shop, SQL: select * from `users`\nwhere `id` = ?)\n",
        "-- fillsql: the log has no values for this statement, which needs 1\nselect * from `users`\nwhere `id` = ?;\n",
    );
}

#[test]
fn an_error_without_its_end() {
    check(
        "(SQL: delete from \"users\" where \"id\" = 5\n[2024-01-27 09:12:50] other\n",
        &format!(
            "-- fillsql: is the statement complete? The log has other lines in the middle of it\n\
             {COMMENT}-- delete from \"users\" where \"id\" = 5;\n"
        ),
    );
}

#[test]
fn a_query_log_that_was_cut() {
    check(
        "\"query\" => \"delete from \"users\" where \"id\" = ?\"\n\"bindings\" => array:1 [\n[2024-01-27 09:12:50] other\n",
        "\
-- fillsql: the log has no values for this statement, which needs 1
-- fillsql: it changes data, so it is a comment until you have checked it
-- delete from \"users\" where \"id\" = ?;
",
    );
}
