// node compare.js PROGRAM PATH...: checks that the page gives the same as the program, with each
// file as a log.
import { spawnSync } from "node:child_process";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { fill } from "../fillsql.js";

const LARGEST_OUTPUT = 2 ** 28;

const [program, ...paths] = process.argv.slice(2);
const wasm = await WebAssembly.compile(readFileSync(new URL("../fillsql.wasm", import.meta.url)));

function filesIn(path) {
  if (!statSync(path).isDirectory()) {
    return [path];
  }
  const entries = readdirSync(path, { withFileTypes: true, recursive: true });
  return entries.filter((entry) => entry.isFile()).map((entry) => join(entry.parentPath, entry.name));
}

function runProgram(log, { isMySql }) {
  const { stdout, stderr, status } = spawnSync(program, isMySql ? ["--mysql"] : [], {
    input: log,
    maxBuffer: LARGEST_OUTPUT,
  });
  if (status !== 0) {
    throw new Error(`the program failed: ${stderr}`);
  }
  return stdout.toString();
}

let statementCount = 0;
const different = [];
for (const file of paths.flatMap(filesIn)) {
  // What is not UTF-8 would not be the same text for the two.
  const log = readFileSync(file).toString();
  for (const isMySql of [false, true]) {
    const statements = await fill(wasm, log, { isMySql });
    statementCount += statements.length;
    if (statements.join("") !== runProgram(log, { isMySql })) {
      different.push(`${file}${isMySql ? " --mysql" : ""}`);
    }
  }
}
console.log(`${statementCount} statements compared`);
if (different.length > 0 || statementCount === 0) {
  console.error(`${different.length} different:\n${different.join("\n")}`);
  process.exitCode = 1;
}
