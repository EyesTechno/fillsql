//! Reads the logs of applications and gives their SQL with the values in place. `main.rs` is the program, and `wasm.rs`
//! what the web page uses.

mod change;
mod collector;
mod entries;
pub mod fill;
mod line;
mod literal;
pub mod log;
mod object;
pub mod options;
mod programs;
mod readers;
mod sql;
mod unquoted;
mod value;
#[cfg(target_arch = "wasm32")]
mod wasm;
