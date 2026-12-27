//! What JavaScript calls: numbers go in and out, and the texts go through the memory, in UTF-8.
//!
//! 1. `input(length)` gives the address where to write the log.
//! 2. `fill_log(is_mysql)` does the work.
//! 3. `text()` and `text_length()` say where the statements are, one after the other.
//! 4. `lengths()` and `lengths_length()` say where the length of each statement is, as JavaScript counts it.

use crate::fill::Dialect;
use crate::log::Log;
use std::cell::RefCell;

#[derive(Default)]
struct Memory {
    input: Vec<u8>,
    text: String,
    lengths: Vec<u32>,
}

thread_local! {
    static MEMORY: RefCell<Memory> = RefCell::default();
}

#[no_mangle]
pub extern "C" fn input(length: usize) -> *mut u8 {
    MEMORY.with_borrow_mut(|memory| {
        memory.input = vec![0; length];
        memory.input.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn fill_log(is_mysql: bool) {
    MEMORY.with_borrow_mut(|memory| {
        let dialect = if is_mysql { Dialect::MySql } else { Dialect::Unknown };
        let mut log = Log::new(dialect);
        let input = String::from_utf8_lossy(&memory.input);
        let mut statements: Vec<String> = input.split_inclusive('\n').flat_map(|line| log.read(line)).collect();
        statements.extend(log.finish());
        memory.lengths = statements.iter().map(|statement| statement.encode_utf16().count() as u32).collect();
        memory.text = statements.concat();
    });
}

#[no_mangle]
pub extern "C" fn text() -> *const u8 {
    MEMORY.with_borrow(|memory| memory.text.as_ptr())
}

#[no_mangle]
pub extern "C" fn text_length() -> usize {
    MEMORY.with_borrow(|memory| memory.text.len())
}

#[no_mangle]
pub extern "C" fn lengths() -> *const u32 {
    MEMORY.with_borrow(|memory| memory.lengths.as_ptr())
}

#[no_mangle]
pub extern "C" fn lengths_length() -> usize {
    MEMORY.with_borrow(|memory| memory.lengths.len())
}
