import { expect, test } from "vitest";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { answerText, filesOf, hired, knowsRule, openAgent, readForm, runsOf, withPictures } from "../../omp-extension/index.js";

const labels = (question) => question.options.map((o) => o.label);

test("starts a new chat like its own, but for what the user named", () => {
  const ctx = { models: { resolve: (name) => (name === "opus" ? { provider: "anthropic", id: "opus-5" } : undefined) } };
  const own = { model: "openai/sol", level: "low" };
  expect(runsOf({}, ctx, own)).toEqual({ program: "omp", ...own });
  expect(runsOf({ model: "opus", thinking: "High" }, ctx, own)).toEqual({ program: "omp", model: "anthropic/opus-5", level: "high" });
  expect(runsOf({ program: "codex" }, ctx, own)).toEqual({ program: "codex", model: "", level: "" });
  expect(() => runsOf({ model: "opsu" }, ctx, own)).toThrow("no model opsu");
});

test("one pick-one question, with the agent's recommendation", () => {
  const { about, questions } = readForm(`<form><p>Sessions are lost on restart.</p><fieldset><legend>Session store</legend>
    <label><input type="radio" name="store" value="sqlite" checked> SQLite: one file &amp; no service</label>
    <label><input value="redis" name="store" type="radio"> <b>Redis</b></label></fieldset></form>`);
  expect(about).toBe("Sessions are lost on restart.");
  expect(questions).toHaveLength(1);
  expect(questions[0]).toMatchObject({ question: "Session store", multi_select: false, selected: [0] });
  expect(labels(questions[0])).toEqual(["SQLite: one file & no service", "Redis"]);
});

test("the files a call changes", () => {
  const project = join(tmpdir(), "game");
  const files = (tool, input) => filesOf(tool, input, join(project, "src"), project);
  expect(files("write", { path: "a.ts", content: "@@" + ":open no.ts" })).toEqual(["src/a.ts"]);
  expect(files("edit", { input: `@@${":open"} ../b c.ts\n@@${":find"}\nx\n@@\u200b:open ${join(project, "d.ts")}\n@@${":open"} ../b c.ts` })).toEqual(["b c.ts", "d.ts"]);
  expect(files("edit", { path: "e.ts" })).toEqual(["src/e.ts"]);
  expect(files("write", { path: "local://notes.md" })).toEqual([]);
  expect(files("write", { path: join(tmpdir(), "x.ts") })).toEqual([]);
  expect(files("write", undefined)).toEqual([]);
  expect(files("bash", { path: "a.ts" })).toEqual([]);
});

test("a form with every kind of control", () => {
  const { about, questions } = readForm(`<form>
    <h3>Before I start</h3><ul><li>First fact</li><li>Second</li></ul>
    <p>Which extras?</p>
    <label><input type="checkbox" name="extras" value="a" checked> Logs</label>
    <label><input type="checkbox" name="extras" value="b"> Alerts</label>
    <fieldset><legend>Limits</legend><p>Per user.</p>
      <label>Lifetime (days) <input type="number" name="days" value="30" placeholder="your name here"></label></fieldset>
    <label>Region <select name="region"><option value="">Choose…</option><option selected>EU</option><option>US</option></select></label>
    <label for="n">Notes</label><textarea id="n" name="notes">keep <b>this</b></textarea>
    <label><input type="checkbox" name="backup"> Take a backup first</label>
    <input type="hidden" name="secret" value="x"></form>`);
  expect(about).toBe("Before I start\n• First fact\n• Second");
  expect(questions.map((q) => q.question)).toEqual(
    ["Which extras?", "Limits\nPer user.\nLifetime (days)", "Region", "Notes", "Take a backup first"]);
  expect(questions[0]).toMatchObject({ multi_select: true, selected: [0] });
  expect(questions[1]).toMatchObject({ options: [], value: "30" });
  expect([labels(questions[2]), questions[2].selected]).toEqual([["EU", "US"], [0]]);
  expect(questions[3].value).toBe("keep <b>this</b>");
  expect([labels(questions[4]), questions[4].selected]).toEqual([["Yes", "No"], [1]]);
});

test("yes/no cards", () => {
  const { about, questions } = readForm(`<form><p>Which should I fix?</p><booldeck yes="Fix" no="Ignore">
    <card name="slow"><pre class="mermaid">a --> b</pre><p>Slow orders page</p></card>
    <card name="badge" no="Later"><p>Stale badge</p></card><card name="look"><img src="a.png" alt="The new look"></card></booldeck></form>`);
  expect(about).toBe("Which should I fix?");
  expect(questions.map((q) => q.question)).toEqual(["Slow orders page", "Stale badge", "The new look"]);
  expect(questions.map(labels)).toEqual([["Fix", "Ignore"], ["Fix", "Later"], ["Fix", "Ignore"]]);
  expect(questions.every((q) => q.card)).toBe(true);
  expect(questions[0].pictures).toEqual([`data:text/x-mermaid;base64,${Buffer.from("a --> b").toString("base64")}`]);
});

test("odd forms never throw, and can always be answered", () => {
  for (const html of ["", "<form>", "&#99999999999; &bogus; <label>", "<label><input type=radio name=x></label>",
    "</label></card></select></textarea></legend>", "<select><option>", "<textarea name=a><input name=b", "a < b <p>c"]) {
    expect(readForm(html).questions.length).toBeGreaterThan(0);
  }
});

test("the answer names its question only when there are several", () => {
  const questions = [{ question: "Store\nsmall print" }, { question: "Days" }];
  expect(answerText(questions, ["SQLite", "30"])).toBe("Store: SQLite\nDays: 30");
  expect(answerText(questions.slice(0, 1), ["SQLite"])).toBe("SQLite");
});

test("pictures go into the message itself", () => {
  const dir = mkdtempSync(join(tmpdir(), "ma-"));
  const path = join(dir, "1.jpg");
  writeFileSync(path, "abc");
  const picture = { type: "image", data: "YWJj", mimeType: "image/jpeg" };
  expect(withPictures("look", [path])).toEqual([{ type: "text", text: "look" }, picture]);
  expect(withPictures("", [path])).toEqual([picture]);
  rmSync(dir, { recursive: true });
  expect(() => withPictures("", [path])).toThrow(); // reported to the user by the caller
});

test("the rule is sent once, and again after a compaction", () => {
  const rule = { type: "custom_message", customType: "mouse-alerts.rule" };
  const said = { type: "message" };
  expect(knowsRule([])).toBe(false);
  expect(knowsRule([said, { type: "custom_message", customType: "other" }])).toBe(false);
  expect(knowsRule([rule, said, said])).toBe(true);
  expect(knowsRule([rule, said, { type: "compaction" }, said])).toBe(false);
  expect(knowsRule([rule, { type: "compaction" }, rule, said])).toBe(true);
});

test("reads the pictures of a question", () => {
  const form = readForm(`<form><fieldset><legend>Pick</legend><img src="a.png"><svg viewBox="0 0 1 1"></svg>
    <label><input type="radio" name="x" value="1"> One</label><label><input type="radio" name="x" value="2"> Two</label></fieldset></form>`);
  expect(form.questions[0].pictures[0]).toBe("a.png");
  expect(atob(form.questions[0].pictures[1].split(",")[1])).toBe(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"></svg>`);
});

test("hires whom the user kept, with what each was to know", () => {
  const team = [{ name: "Shop", know: "prices" }, { name: "Snow", know: "slopes" }];
  expect(hired(team, ["Hire all 2"])).toBe(team);
  expect(hired(team, ["hire", JSON.stringify([{ at: 1, name: "Slope", leads: true }])])).toEqual([{ name: "Slope", leads: true, know: "slopes" }]);
  expect(hired(team, ["only the shop"])).toBeUndefined();
});

test("the agent for the PC finds only chats that are open", () => {
  const dir = mkdtempSync(join(tmpdir(), "ma-"));
  const file = join(dir, "agents.json");
  writeFileSync(file, JSON.stringify([{ session: "a", project: "Game" }]));
  expect(openAgent(file, "a").project).toBe("Game");
  expect(openAgent(file, "b")).toBeUndefined();
  expect(openAgent(join(dir, "none.json"), "a")).toBeUndefined();
  rmSync(dir, { recursive: true });
});
