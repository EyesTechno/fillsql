use std::io::{self, BufRead, IsTerminal, Write};
use std::process::ExitCode;

mod change;
mod fill;
mod line;
mod literal;
mod object;
mod options;
mod readers;
mod sql;
mod value;

use fill::Dialect;
use line::Line;
use options::{Action, HELP};
use readers::Readers;

const FAILURE: u8 = 2;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("fillsql: {message}");
            ExitCode::from(FAILURE)
        }
    }
}

fn run() -> Result<(), String> {
    let options = match options::parse(std::env::args().skip(1))? {
        Action::Help => return print(HELP),
        Action::Version => return print(concat!("fillsql ", env!("CARGO_PKG_VERSION"), "\n")),
        Action::Fill(options) => options,
    };
    if options.files.is_empty() {
        if io::stdin().is_terminal() {
            return Err("it reads a log: fillsql app.log, or: npm start | fillsql".to_string());
        }
        return fill_log(io::stdin().lock(), options.dialect);
    }
    for path in &options.files {
        let file = std::fs::File::open(path).map_err(|error| format!("{path}: {error}"))?;
        fill_log(io::BufReader::new(file), options.dialect)?;
    }
    Ok(())
}

/// Prints each statement as soon as its values are known, so that `tail -f app.log | fillsql` works.
fn fill_log(mut log: impl BufRead, dialect: Dialect) -> Result<(), String> {
    let mut readers = Readers::new();
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        let length = log.read_until(b'\n', &mut bytes).map_err(|error| error.to_string())?;
        let statements =
            if length == 0 { readers.finish() } else { readers.read(&Line::new(&String::from_utf8_lossy(&bytes))) };
        for statement in &statements {
            print(&fill::fill(statement, dialect))?;
        }
        if length == 0 {
            return Ok(());
        }
    }
}

/// Writes the result. `fillsql ... | head -1` closes the pipe early, and that is not a failure.
fn print(text: &str) -> Result<(), String> {
    let mut output = io::stdout();
    match output.write_all(text.as_bytes()).and_then(|()| output.flush()) {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => std::process::exit(0),
        written => written.map_err(|error| error.to_string()),
    }
}
