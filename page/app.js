import { EXAMPLE } from "./example.js";

const COPIED_TIME = 2000;
const NOTE = "-- fillsql: ";

const byId = (id) => document.getElementById(id);
const source = byId("source");
const result = byId("result");
const status = byId("status");
const copyButton = byId("copy");
const database = byId("database");

const worker = new Worker("worker.js", { type: "module" });
let isWorking = false;
let isOutdated = false;
let sql = "";

/** Asks for the result. While the worker has a log, only the last version of the next one waits. */
function update() {
  if (isWorking) {
    isOutdated = true;
    return;
  }
  isWorking = true;
  worker.postMessage({ log: source.value, options: { isMySql: database.value === "mysql" } });
}

worker.onmessage = ({ data }) => {
  isWorking = false;
  if (isOutdated) {
    isOutdated = false;
    update();
  } else if (data.error) {
    showResult([], data.error);
  } else {
    showResult(data.statements, summary(data.statements));
  }
};

worker.onerror = () => showResult([], "The program could not start. This page needs a recent browser.");

function showResult(statements, message) {
  sql = statements.join("");
  result.replaceChildren(...statements.map(elementOf));
  copyButton.disabled = sql === "";
  status.textContent = message;
}

function elementOf(statement) {
  const element = document.createElement(hasNote(statement) ? "mark" : "span");
  element.textContent = statement;
  return element;
}

function hasNote(statement) {
  return statement.startsWith(NOTE);
}

function summary(statements) {
  if (source.value.trim() === "") {
    return "The statements will be here.";
  }
  if (statements.length === 0) {
    return "No SQL found in this log.";
  }
  const count = statements.length === 1 ? "1 statement" : `${statements.length} statements`;
  const noted = statements.filter(hasNote).length;
  return noted === 0 ? `${count}.` : `${count}, ${noted} with a comment to read.`;
}

async function copy() {
  try {
    await navigator.clipboard.writeText(sql);
    copyButton.textContent = "Copied";
  } catch {
    getSelection().selectAllChildren(result);
    copyButton.textContent = "Selected: copy it";
  }
  setTimeout(() => {
    copyButton.textContent = "Copy";
  }, COPIED_TIME);
}

function clear() {
  source.value = "";
  source.focus();
  update();
}

/** What a person pastes takes the place of the example. */
function selectExample() {
  if (source.value === EXAMPLE) {
    source.select();
  }
}

source.value = EXAMPLE;
source.addEventListener("input", update);
source.addEventListener("focus", selectExample);
database.addEventListener("input", update);
copyButton.addEventListener("click", copy);
byId("clear").addEventListener("click", clear);
update();
