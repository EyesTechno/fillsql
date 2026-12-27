use std::io::Write;
use std::process::{Command, Stdio};
use std::thread;

pub fn fillsql(arguments: &[&str], log: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_fillsql"))
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let log = log.as_bytes().to_vec();
    // In another thread, because the program stops writing until somebody reads what it has written.
    let writer = thread::spawn(move || stdin.write_all(&log).unwrap());
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap();
    String::from_utf8(output.stdout).unwrap()
}

/// Checks what the program prints, without options.
#[track_caller]
pub fn check(log: &str, expected: &str) {
    assert_eq!(fillsql(&[], log), expected);
}
