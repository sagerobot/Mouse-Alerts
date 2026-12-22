// Installed by Mouse Alerts (Settings > General > Claude Code integration), which overwrites this
// file when it updates. It does not raise alerts: the Stop hook does. It only carries the reply
// you type in the alert box back into the session, and closes the box if you answer here instead.
const HOOK = "__MOUSE_ALERTS_HOOK__";

async function carryReply($) {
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
    if (!answer.reply) return;
    const sent = await $.prompt.submit({ text: answer.reply, asUser: true });
    if (sent?.drop) $.ui.log(`Mouse Alerts couldn't send your reply: ${answer.reply}`);
    return;
  }
}

/** Whatever this session has in the box is dealt with. */
async function closeBox($) {
  try {
    await $.process.run([HOOK, "--prompted", await $.session.id()], { timeoutMs: 2000 });
  } catch {
    // Mouse Alerts isn't running: nothing to close
  }
}

export function register(on) {
  // Tells the Stop hook, which inherits it, that this session can take a reply.
  on("session.start", async ($, e, next) => {
    await $.env.set("MOUSE_ALERTS_REPLY", "1");
    return next(e);
  });

  // The session is working again, so "waiting for you" is no longer true. Waited for, so that it
  // can't overtake the alert at the end of this same turn.
  on("prompt.submit", async ($, e, next) => {
    await closeBox($);
    return next(e);
  }).catch(($, e, next) => next(e)); // whatever goes wrong here, your prompt still goes through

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
