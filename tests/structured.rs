//! Logs that have each entry inside JSON, CSV or the lines of syslog.

mod common;

use common::check;

#[test]
fn a_message_in_json() {
    check(
        r#"{"@timestamp":"2024-05-09T05:51:55Z","message":"select a\nfrom t\nwhere b=? and c=?","logger_name":"org.hibernate.SQL","thread_name":"nio-1","level":"DEBUG"}
{"@timestamp":"2024-05-09T05:51:55Z","message":"binding parameter [1] as [VARCHAR] - [it's]","logger_name":"org.hibernate.type.descriptor.sql.BasicBinder","thread_name":"nio-1","level":"TRACE"}
{"@timestamp":"2024-05-09T05:51:55Z","message":"binding parameter [2] as [BIGINT] - [4]","logger_name":"org.hibernate.type.descriptor.sql.BasicBinder","thread_name":"nio-1","level":"TRACE"}
{"level":30,"time":1784115851136,"msg":"request failed","err":{"type":"Error","message":"Failed query: select $1\nparams: x"}}
"#,
        "select a\nfrom t\nwhere b='it''s' and c=4;\nselect 'x';\n",
    );
}

#[test]
fn a_template_of_serilog() {
    let text = r"Executed DbCommand ({elapsed}ms) [Parameters=[{parameters}], CommandType='{commandType}', CommandTimeout='30']{newLine}{commandText}";
    check(
        &format!(
            "{{\"@t\":\"2024-05-09\",\"@mt\":\"{text}\",\"elapsed\":\"3\",\"parameters\":\"@p0='7'\",\
             \"commandType\":\"Text\",\"newLine\":\"\\n\",\"commandText\":\"SELECT @p0\"}}\n"
        ),
        "SELECT 7;\n",
    );
}

#[test]
fn a_statement_and_its_values_in_json() {
    check(
        r#"{"level":"error","module":"pgx","pgx":{"args":[5,"a"],"sql":"SELECT a from t where b = $1 and c = $2"},"message":"Query"}
app_1  | {"query":"UPDATE t SET a = ? WHERE b = ?","parameters":[null,2],"driverError":{"length":105}}
{"timestamp":"2024-05-09T05:51:55Z","query":"SELECT $1","params":"[\"x\"]","duration":3}
"#,
        "SELECT a from t where b = 5 and c = 'a';\nUPDATE t SET a = NULL WHERE b = 2;\nSELECT 'x';\n",
    );
}

#[test]
fn a_message_in_an_object_with_a_key_in_each_line() {
    check(
        r#"{
    "sql": "Executing (default): SELECT \"id\" FROM \"video\";",
    "tags": [
        "sql"
    ],
    "level": "debug"
}
[2022-05-11T04:45:50.572Z] INFO (9154 on host):
    module: "database"
    message: "[sequelize] Executing (default): SELECT \"text\" FROM \"Data\";"
{
    "message": "Failed query: select \"id\" from \"posts\" where \"id\" = $1\nparams: 7",
    "stack": "Error: Failed query"
}
"#,
        "SELECT \"id\" FROM \"video\";\nSELECT \"text\" FROM \"Data\";\nselect \"id\" from \"posts\" where \"id\" = 7;\n",
    );
}

#[test]
fn a_line_that_docker_has_cut() {
    check(
        r#"{"log":"query: DELETE FROM t WHERE a = 1 A","stream":"stdout","time":"2024-06-06T02:40:28.933818881Z"}
{"log":"ND b = 2 -- PARAMETERS: []\n","stream":"stdout","time":"2024-06-06T02:40:28.933818881Z"}
"#,
        "DELETE FROM t WHERE a = 1 AND b = 2;\n",
    );
}

#[test]
fn a_statement_with_each_line_in_an_object_is_not_cut() {
    let interrupted = "-- fillsql: is the statement complete? The log has other lines in the middle of it\n\
                       -- fillsql: it changes data, so it is a comment until you have checked it\n";
    let output = common::fillsql(
        &[],
        "{\"level\":\"info\",\"message\":\"query: DELETE FROM t\"}\n{\"level\":\"info\",\"message\":\"ok\"}\n\
         {\"level\":\"info\",\"message\":\"  WHERE a = 1\"}\n",
    );
    assert_eq!(output, format!("{interrupted}-- DELETE FROM t;\n"));
}

const FILLED: &str = "SELECT \"a\"\nFROM t WHERE b = 'it''s, \"x\"';\nSELECT 1;\n";

#[test]
fn postgresql_in_json() {
    check(
        r#"{"timestamp":"2024-05-09 05:51:55.377 UTC","pid":23047,"error_severity":"LOG","message":"execute S_1: SELECT \"a\"\nFROM t WHERE b = $1","detail":"parameters: $1 = 'it''s, \"x\"'","backend_type":"client backend"}
{"level":"info","logger":"postgres","msg":"record","record":{"process_id":"140","error_severity":"LOG","message":"statement: SELECT 1"}}
"#,
        FILLED,
    );
}

#[test]
fn a_message_in_a_row_of_csv() {
    check(
        r#""timestamp","source","message"
"2023-01-05T10:50:35.998-05:00","web","DEBUG: ('SELECT ""a"", """" FROM ""t"" WHERE ""b"" = ?', ['x'])"
"2023-01-05T10:50:36.998-05:00","web","Hibernate: select ""a"" from ""t"""
"#,
        "SELECT \"a\", \"\" FROM \"t\" WHERE \"b\" = 'x';\nselect \"a\" from \"t\";\n",
    );
}

#[test]
fn postgresql_in_csv() {
    check(
        r#"2024-05-09 05:51:55.377 UTC,"u","d",23047,"127.0.0.1:37008",61033dc2.5c,31,"SELECT",2024-05-09 05:51:10 UTC,10/336,0,LOG,00000,"execute S_1: SELECT ""a""
FROM t WHERE b = $1","parameters: $1 = 'it''s, ""x""'",,,,,,,,"","client backend"
2024-05-09 05:51:56.377 UTC,"u","d",23047,"127.0.0.1:37008",61033dc2.5c,32,"SELECT",2024-05-09 05:51:10 UTC,10/336,0,LOG,00000,"statement: SELECT 1",,,,,,,,,"","client backend"
"#,
        FILLED,
    );
}

#[test]
fn postgresql_in_syslog() {
    check(
        "\
May 17 14:26:16 host postgres[792]: [21-1] 2024-05-09 [792] LOG:  execute S_1: SELECT \"a\"
May 17 14:26:16 host postgres[793]: [4-1] 2024-05-09 [793] LOG:  statement: SELECT 1
May 17 14:26:16 host postgres[792]: [21-2] #011FROM t WHERE
May 17 14:26:16 host postgres[792]: [21-3]  b = $1
May 17 14:26:16 host postgres[792]: [21-4] 2024-05-09 [792] DETAIL:  parameters: $1 = 'it''s, \"x\"'
",
        FILLED,
    );
}

/// Journald writes its header before each line, and has no number for the lines of an entry.
#[test]
fn postgresql_in_journald() {
    check(
        "\
May 17 14:26:16 host postgres[792]: 2024-05-09 05:51:56 UTC [792] LOG:  execute S_1: SELECT \"a\"
May 17 14:26:16 host postgres[792]: \tFROM t WHERE b = $1
May 17 14:26:16 host postgres[792]: 2024-05-09 05:51:56 UTC [792] DETAIL:  parameters: $1 = 'it''s, \"x\"'
May 17 14:26:16 host postgres[793]: 2024-05-09 05:51:56 UTC [793] LOG:  statement: SELECT 1
",
        FILLED,
    );
}

#[test]
fn a_part_that_syslog_has_lost() {
    check(
        "\
May 17 14:26:16 host postgres[792]: [21-1] LOG:  statement: DELETE FROM t
May 17 14:26:16 host postgres[792]: [21-3] #011OR b = 2
",
        "\
-- fillsql: is the statement complete? The log does not have the end of one of its lines
-- fillsql: it changes data, so it is a comment until you have checked it
-- DELETE FROM t
-- OR b = 2;
",
    );
}
