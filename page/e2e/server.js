// Serves the page, for the browser tests and to try it by hand.
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { extname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";

const FOLDER = fileURLToPath(new URL("..", import.meta.url));
const TYPES = {
  ".html": "text/html",
  ".js": "text/javascript",
  ".css": "text/css",
  ".wasm": "application/wasm",
};
const port = Number(process.env.PORT) || 8127;

createServer(async (request, response) => {
  // In a folder, as in GitHub Pages.
  const path = normalize(new URL(request.url, "http://localhost").pathname.replace(/^\/fillsql\//, "/"));
  const file = path === "/" ? "index.html" : path;
  try {
    const body = await readFile(join(FOLDER, file));
    response.writeHead(200, { "Content-Type": TYPES[extname(file)] ?? "text/plain" }).end(body);
  } catch {
    response.writeHead(404).end();
  }
}).listen(port, "localhost", () => console.log(`http://localhost:${port}/fillsql/`));
