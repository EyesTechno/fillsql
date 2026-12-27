import { EXAMPLE } from "./example.js";

const COPIED_TIME = 2000;
const NOTE = "-- fillsql: ";
/** In characters. */
const LONGEST_EDITABLE = 300_000;
const SHOWN_START = 20_000;
/** Statements. */
const MOST_SHOWN = 5_000;

const byId = (id) => document.getElementById(id);
const source = byId("source");
const largeNote = byId("large-note");
const result = byId("result");
const moreNote = byId("more-note");
const status = byId("status");
const copyButton = byId("copy");
const database = byId("database");

const worker = new Worker("worker.js", { type: "module" });
let isWorking = false;
let isOutdated = false;
let sql = "";
/** The whole log, if the box has only its start. */
let largeLog = "";

const currentLog = () => largeLog || source.value;

/** Asks for the result. While the worker has a log, only the last version of the next one waits. */
function update() {
  if (isWorking) {
    isOutdated = true;
    return;
  }
  isWorking = true;
  worker.postMessage({ log: currentLog(), options: { isMySql: database.value === "mysql" } });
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
  result.replaceChildren(...statements.slice(0, MOST_SHOWN).map(elementOf));
  const hidden = statements.length - MOST_SHOWN;
  moreNote.hidden = hidden <= 0;
  moreNote.textContent = `${hidden} more statements are not shown here. Copy takes all of them.`;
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
  if (currentLog().trim() === "") {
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

/** A browser can stop for a minute to show a large text in a box where it can be edited. */
function pasteLargeLog(event) {
  const pasted = event.clipboardData.getData("text/plain");
  if (pasted.length <= LONGEST_EDITABLE || source.readOnly) {
    return;
  }
  event.preventDefault();
  const { value, selectionStart, selectionEnd } = source;
  setLog(value.slice(0, selectionStart) + pasted + value.slice(selectionEnd));
  update();
}

/** Shows the log in the box, or only its start if it is large. */
function setLog(log) {
  const isLarge = log.length > LONGEST_EDITABLE;
  largeLog = isLarge ? log : "";
  source.value = isLarge ? log.slice(0, log.lastIndexOf("\n", SHOWN_START) + 1 || SHOWN_START) : log;
  source.readOnly = isLarge;
  largeNote.hidden = !isLarge;
}

function clear() {
  setLog("");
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
source.addEventListener("paste", pasteLargeLog);
database.addEventListener("input", update);
copyButton.addEventListener("click", copy);
byId("clear").addEventListener("click", clear);
update();
