use std::io::Write;
use std::process::{Command, Stdio};

pub fn fillsql(arguments: &[&str], log: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_fillsql"))
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(log.as_bytes()).unwrap();
    String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
}

/// Checks what the program prints, without options.
#[track_caller]
pub fn check(log: &str, expected: &str) {
    assert_eq!(fillsql(&[], log), expected);
}
