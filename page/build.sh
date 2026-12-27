#!/usr/bin/env bash
# Builds the program for the browser, next to the page that uses it.
set -euo pipefail

cd "$(dirname "$0")/.."
cargo rustc --locked --release --lib --crate-type cdylib --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/fillsql.wasm page/
