import { AxeBuilder } from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

const LOG = 'query: SELECT * FROM "users" WHERE "name" = $1 -- PARAMETERS: ["O\'Brien"]\n';
const FILLED = "SELECT * FROM \"users\" WHERE \"name\" = 'O''Brien';\n";
const EXAMPLE_STATUS = "3 statements, 1 with a comment to read.";

const source = (page) => page.getByLabel("Your log");
const result = (page) => page.getByRole("region", { name: "SQL" });
const status = (page) => page.getByRole("status");
const textOf = (locator) => locator.evaluate((element) => element.textContent);

async function openExample(page) {
  await page.goto("");
  await expect(status(page)).toHaveText(EXAMPLE_STATUS);
}

async function fillLog(page, log) {
  await page.goto("");
  await source(page).fill(log);
}

test("shows an example, with what is not sure marked", async ({ page }) => {
  await openExample(page);
  await expect(result(page)).toContainText("name='O''Brien' and born<'1990-05-24' limit 10;");
  await expect(result(page).locator("mark")).toHaveCount(1);
  await expect(result(page).locator("mark")).toContainText('-- DELETE FROM "sessions"');
});

test("fills the log that a person pastes", async ({ page }) => {
  await fillLog(page, LOG);
  await expect(status(page)).toHaveText("1 statement.");
  expect(await textOf(result(page))).toBe(FILLED);
});

test("writes a text as the database needs it", async ({ page }) => {
  await fillLog(page, String.raw`query: SELECT ? -- PARAMETERS: ["a\\b"]`);
  await page.getByLabel("Database").selectOption("MySQL or MariaDB");
  await expect(result(page)).toHaveText(String.raw`SELECT 'a\\b';`);
  await page.getByLabel("Database").selectOption("PostgreSQL or another");
  await expect(result(page)).toContainText(String.raw`SELECT 'a\b';`);
});

test("says that a log has no SQL", async ({ page }) => {
  await fillLog(page, "18:36:00.991 INFO ok\n");
  await expect(status(page)).toHaveText("No SQL found in this log.");
  await expect(page.getByRole("button", { name: "Copy" })).toBeDisabled();
  await page.getByRole("button", { name: "Clear" }).click();
  await expect(status(page)).toHaveText("The statements will be here.");
});

test("copies the statements", async ({ page, context, browserName }) => {
  test.skip(browserName !== "chromium", "only Chromium lets a test read the clipboard");
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await fillLog(page, LOG);
  await expect(status(page)).toHaveText("1 statement.");
  await page.getByRole("button", { name: "Copy" }).click();
  await expect(page.getByRole("button", { name: "Copied" })).toBeVisible();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(FILLED);
});

test("a paste takes the place of the example, but not of the log of the person", async ({ page }) => {
  await page.goto("");
  await source(page).focus();
  await page.keyboard.insertText("one\n");
  await expect(source(page)).toHaveValue("one\n");
  await page.getByRole("button", { name: "Clear" }).focus();
  await source(page).focus();
  await page.keyboard.insertText("two\n");
  await expect(source(page)).toHaveValue("one\ntwo\n");
});

test("a large log does not lose what the person writes later", async ({ page }) => {
  await page.goto("");
  // Chromium can take half a minute to type so many lines, so they are put there at once.
  await source(page).evaluate((element, log) => {
    element.value = log;
    element.dispatchEvent(new Event("input"));
  }, LOG.repeat(1000));
  await source(page).fill(LOG);
  await expect(status(page)).toHaveText("1 statement.");
});

/** Not with `ClipboardEvent`, because Firefox takes the text out of the ones that a page makes. */
async function pasteOver(page, log) {
  await source(page).evaluate((element, text) => {
    const clipboardData = new DataTransfer();
    clipboardData.setData("text/plain", text);
    element.select();
    element.dispatchEvent(Object.assign(new Event("paste", { cancelable: true }), { clipboardData }));
  }, log);
}

test("reads all of a large log, and shows only the start of it and of its statements", async ({ page }) => {
  await page.goto("");
  await pasteOver(page, LOG.repeat(6000));
  await expect(status(page)).toHaveText("6000 statements.");
  await expect(page.getByText("This log is large")).toBeVisible();
  await expect(source(page)).not.toBeEditable();
  expect((await source(page).inputValue()).length).toBeLessThan(LOG.length * 1000);
  await expect(page.getByText("1000 more statements are not shown here.")).toBeVisible();
  await expect(result(page).locator("span")).toHaveCount(5000);
});

test("after a large log, the box can be written again", async ({ page }) => {
  await page.goto("");
  await pasteOver(page, LOG.repeat(6000));
  await expect(status(page)).toHaveText("6000 statements.");
  await page.getByRole("button", { name: "Clear" }).click();
  await expect(status(page)).toHaveText("The statements will be here.");
  await expect(page.getByText("This log is large")).toBeHidden();
  await source(page).fill(LOG);
  await expect(status(page)).toHaveText("1 statement.");
  await expect(page.getByText("more statements are not shown")).toBeHidden();
});

test("copies the statements that are not shown too", async ({ page, context, browserName }) => {
  test.skip(browserName !== "chromium", "only Chromium lets a test read the clipboard");
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.goto("");
  await pasteOver(page, LOG.repeat(6000));
  await expect(status(page)).toHaveText("6000 statements.");
  await page.getByRole("button", { name: "Copy" }).click();
  await expect(page.getByRole("button", { name: "Copied" })).toBeVisible();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(FILLED.repeat(6000));
});

test("sends nothing to other computers, and nothing at all after it has started", async ({ page, baseURL }) => {
  const addresses = [];
  page.on("request", (request) => addresses.push(request.url()));
  await openExample(page);
  expect(addresses.filter((address) => !address.startsWith(baseURL) && !address.startsWith("data:"))).toEqual([]);
  addresses.length = 0;
  await source(page).fill(LOG);
  await expect(status(page)).toHaveText("1 statement.");
  expect(addresses).toEqual([]);
});

for (const colorScheme of ["light", "dark"]) {
  test(`has no accessibility problems in ${colorScheme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme });
    await openExample(page);
    expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
  });
}

test("the page is not wider than the screen", async ({ page }) => {
  await openExample(page);
  const extra = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(extra).toBeLessThanOrEqual(0);
});

test("no text of a button or of the select is cut", async ({ page }) => {
  await openExample(page);
  const cut = await page.locator("button, select").evaluateAll((elements) => {
    const isCut = (element) => {
      const width = element.getBoundingClientRect().width;
      element.style.cssText = "flex: none; width: max-content";
      const wanted = element.getBoundingClientRect().width;
      element.style.cssText = "";
      return width < wanted - 1;
    };
    return elements.filter(isCut).map((element) => element.id);
  });
  expect(cut).toEqual([]);
});
