// Calls the program, compiled to WebAssembly. src/wasm.rs explains the steps.

/**
 * Gives the statements of `log`, each one with its values in place, its comments and its last line
 * break. `program` is the compiled `fillsql.wasm`.
 */
export async function fill(program, log, { isMySql }) {
  // The memory only grows, so each log gets its own and the browser frees it afterwards.
  const { exports } = await WebAssembly.instantiate(program);
  try {
    write(exports, log);
    exports.fill_log(isMySql);
  } catch {
    // The memory ended, or there is a fault in the program.
    throw new Error("The program stopped while it was reading. Try a part of the log.");
  }
  return readStatements(exports);
}

function write(exports, text) {
  const bytes = new TextEncoder().encode(text);
  const address = exports.input(bytes.length);
  new Uint8Array(exports.memory.buffer, address, bytes.length).set(bytes);
}

function readStatements(exports) {
  const { buffer } = exports.memory;
  const text = new TextDecoder("utf-8", { ignoreBOM: true }).decode(
    new Uint8Array(buffer, exports.text(), exports.text_length()),
  );
  let end = 0;
  return Array.from(new Uint32Array(buffer, exports.lengths(), exports.lengths_length()), (length) => {
    const start = end;
    end += length;
    return text.slice(start, end);
  });
}
