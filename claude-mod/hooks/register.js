// Installed by Mouse Alerts (Settings > General > Claude Code integration), which overwrites this
// file when it updates. It does not raise alerts: the Stop hook does. It only carries the reply
// you type in the alert box back into the session, and closes the box if you answer here instead.
const HOOK = "__MOUSE_ALERTS_HOOK__";
/** What the box needs of Claude's messages, or null when you turned that off. */
const RULE = "__MOUSE_ALERTS_RULE__";

/** Pictures sent with a reply. A mod can't put one in the prompt, so Claude opens the file. */
const pictures = new Set();
const samePath = path => String(path).replaceAll("/", "\\").toLowerCase();

function promptFor({ reply, pictures: attached = [] }) {
  for (const path of attached) pictures.add(samePath(path));
  const files = attached.map(path => `I attached a picture. Open it with the Read tool: ${path}`);
  return [reply, ...files].filter(Boolean).join("\n\n");
}

async function carryReply($) {
  if (await isHosted($)) return;
  const session = await $.session.id();
  for (;;) {
    let answer;
    try {
      // Ends when the alert does. It returns `again` before the 10-minute limit on a process.
      const run = await $.process.run([HOOK, "--await-reply", session], { timeoutMs: 600000 });
      answer = JSON.parse(run.stdout);
    } catch {
      return; // Mouse Alerts isn't running, or this session is closing
    }
    if (answer.again) continue;
    const text = promptFor(answer);
    if (!text) return;
    const sent = await $.prompt.submit({ text, asUser: true });
    if (sent?.drop) $.ui.log(`Mouse Alerts couldn't send your reply: ${text}`);
    return;
  }
}

let busy = false;

/** Asked on a copy of the conversation that nobody sees, to start the time of the AI's cache of it over. */
const WARM = "This only keeps the cache warm. Reply with just: ok";
async function warm($) {
  let result;
  try {
    // No effort of its own: that could have all of it read anew.
    result = await $.model.fork({ prompt: WARM });
  } catch (error) {
    result = { reason: String(error?.message ?? error) };
  }
  const { cache_read_input_tokens: read = 0, cache_creation_input_tokens: written = 0 } = result.usage ?? {};
  const why = result.reason === "nothing-to-fork" ? "Claude has to answer something first."
    : result.isAnswered || read ? "" : `Claude didn't answer (${result.reason}).`;
  await tell($, "--warmed", String(read), String(written), why);
}

/** Whether the app runs this chat itself, and so speaks for it. A process that stays open would hold up its next prompt. */
const isHosted = async $ => (await $.env.get("MOUSE_ALERTS_HOSTED")) === await $.session.id();

/** Take whatever you write to this session in the app's chat window, for as long as it is this session. */
async function listen($) {
  const session = await $.session.id();
  if (!(await $.session.surfaces()).length) return;
  while (await $.session.id() === session) {
    let answer;
    try {
      const run = await $.process.run([HOOK, "--listen", session, "warms"], { timeoutMs: 600000 });
      answer = JSON.parse(run.stdout);
    } catch {
      return; // this session is closing
    }
    if (answer.warm) void warm($);
    const text = promptFor(answer);
    // Read at its next step when it is working, instead of after it is done.
    if (text) void $.prompt.submit({ text, asUser: true, ...(busy && { wait: false }) });
  }
}

async function tell($, what, ...more) {
  try {
    await $.process.run([HOOK, what, await $.session.id(), ...more], { timeoutMs: 2000 });
  } catch {
    // Mouse Alerts isn't running
  }
}

/** Whatever this session has in the box is dealt with. */
const closeBox = async $ => { if (!(await isHosted($))) await tell($, "--prompted"); };

/** What Claude is doing, for the dock. A plain `claude -p` run isn't something you can go back to. */
async function report($, state) {
  if ((await $.session.surfaces()).length) await tell($, "--status", state, await $.session.cwd());
}

export function register(on) {
  on("session.state", async ($, e, next) => {
    busy = e.status !== "idle";
    // A dialog is one you opened yourself.
    if (e.waitingFor !== "dialog open") await report($, { busy: "working", waiting: "waiting", idle: "idle" }[e.status]);
    return next(e);
  });
  on("session.end", async ($, e, next) => {
    await report($, "gone");
    return next(e);
  });

  // Tells the Stop hook, which inherits it, that this session can take a reply (2: with pictures).
  on("session.start", async ($, e, next) => {
    await $.env.set("MOUSE_ALERTS_REPLY", "2");
    void report($, "idle"); // for a chat that the app moved to this terminal
    void listen($);
    return next(e);
  });

  // The session is working again, so "waiting for you" is no longer true. Waited for, so that it
  // can't overtake the alert at the end of this same turn.
  on("prompt.submit", async ($, e, next) => {
    await closeBox($);
    return next(e);
  }).catch(($, e, next) => next(e)); // whatever goes wrong here, your prompt still goes through

  // Sent once per conversation, with your CLAUDE.md. A plain `claude -p` run has no box to answer in.
  on("prompt.context", async ($, e, next) => {
    const context = await next(e);
    if (!RULE || !(await $.session.surfaces()).length) return context;
    return { ...context, blocks: [...context.blocks, { name: "mouseAlerts", text: RULE }] };
  });

  // Claude Code's own guess at your next message, so the box can offer it too.
  on("prompt.suggest", async ($, e, next) => {
    if (e.origin.kind === "suggestion") void tell($, "--guessed", e.text);
    return next(e);
  });

  // You attached these yourself, so don't make Claude ask you whether it may look.
  on("tool.check", { tool: "Read" }, async ($, e, next) => {
    const decided = await next(e);
    return decided.decision === "ask" && pictures.has(samePath(e.input.file_path)) ? { decision: "allow" } : decided;
  });

  // Claude Code leaves the question's hook, and so its box, waiting when you answer in the terminal.
  on("tool.call", { tool: "AskUserQuestion" }, async ($, e, next) => {
    const result = await next(e);
    await closeBox($);
    return result;
  });

  // `agentId` is set when it was a sub-agent that finished.
  on("turn.complete", async ($, e, next) => {
    if (e.agentId === undefined && !e.isAborted) void carryReply($);
    return next(e);
  });
}
