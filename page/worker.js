// Does the work outside the page, so that a large log does not stop it.

import { fill } from "./fillsql.js";

const program = WebAssembly.compileStreaming(fetch("fillsql.wasm"));

onmessage = async ({ data: { log, options } }) => {
  try {
    postMessage({ statements: await fill(await program, log, options) });
  } catch (error) {
    postMessage({ error: error.message });
  }
};
