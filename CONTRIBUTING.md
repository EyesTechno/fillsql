# Contributing

## A log that is read wrongly

Open an issue with the lines of the log, after changing the private values, and say what writes them and its version. Keep the shape of each value: a date stays a date, and a text with a quote keeps its quote. Put them between lines with three backticks, because the spaces matter.

## Run the checks

You need [Rust](https://rustup.rs) 1.80 or later. The program has no dependencies.

```bash
cargo test
cargo fmt --check
cargo clippy --all-targets -- --deny warnings
```

If you change the page, or something that it uses, you also need Node.js 22:

```bash
rustup target add wasm32-unknown-unknown
page/build.sh
cargo build --release
node page/e2e/compare.js target/release/fillsql tests README.md
cd page
npm ci --ignore-scripts
npx playwright install
npm test
```

`compare.js` checks that the page gives the same as the program.

## Where each thing is

| Path | What it does |
| --- | --- |
| `src/collector.rs` | Takes the name of the program out of a line of Docker Compose, Heroku or journald |
| `src/entries/` | Takes the entries out of JSON, CSV and syslog |
| `src/programs.rs` | Gives the lines of each program to its own readers |
| `src/readers/` | One file for each kind of log |
| `src/literal.rs` | Reads the values as JavaScript, Python and Ruby print them |
| `src/sql.rs` | Finds the places of a statement |
| `src/fill.rs` | Writes the values in them |
| `src/change.rs` | Looks for statements that are not complete, above all if they change data |
| `src/wasm.rs`, `page/` | The page |

## Add a kind of log

1. Get lines that the library has really written, and not only the ones of its documentation. Include a value with a quote, an empty one, a statement in several lines and one without values.
2. Write a file in `src/readers/`. If each statement comes after a mark, it only needs a `Format`, as in `src/readers/sequelize.rs`. If not, it implements `Reader`.
3. Add it to the list in `src/readers/mod.rs`. All the readers see every line, so a reader must not take the lines of another one.
4. Add the lines to a file of `tests/`, with the SQL that should come out, and the library to the README.

If a value is not certain, the program has to say so. SQL that looks right and is not is the worst fault that it can have.
