// Installed by Mouse Alerts (Settings > General > OMP integration), which overwrites this file when
// it updates. Shows a box at the mouse when OMP is done, asks a question or needs an approval, and
// carries the answer back. Everything goes to the Mouse Alerts app on this PC, over a named pipe.
import { connect } from "node:net";
import { existsSync } from "node:fs";
import { basename, dirname, join } from "node:path";

const PIPE = "\\\\.\\pipe\\mouse-alerts";
/** Two agents can knock in the instant before the app has its next pipe instance up. */
const BUSY_RETRIES = 20;

/**
 * Send one message; `answer` gets the app's reply, or undefined if there is none. Returns a function
 * that hangs up, which also takes an approval or question off the screen. Never throws, and never
 * keeps OMP running.
 */
function send(message, answer = () => {}) {
	const body = Buffer.from(JSON.stringify(message));
	const head = Buffer.alloc(4);
	head.writeUInt32LE(body.length);
	let socket;
	let retry;
	let done = false;
	const finish = value => {
		if (done) return;
		done = true;
		clearTimeout(retry);
		socket?.destroy();
		answer(value);
	};
	const open = tries => {
		let got = Buffer.alloc(0);
		let connected = false;
		socket = connect(PIPE);
		socket.unref();
		socket.on("connect", () => {
			connected = true;
			socket.write(Buffer.concat([head, body]));
		});
		socket.on("data", chunk => {
			got = Buffer.concat([got, chunk]);
			if (got.length < 4 || got.length < 4 + got.readUInt32LE(0)) return;
			try {
				finish(JSON.parse(got.subarray(4, 4 + got.readUInt32LE(0)).toString()));
			} catch {
				finish();
			}
		});
		socket.on("error", error => {
			if (connected || error.code === "ENOENT" || tries >= BUSY_RETRIES) return finish();
			retry = setTimeout(open, 50, tries + 1);
			retry.unref?.();
		});
		socket.on("close", () => connected && finish());
	};
	open(0);
	return () => finish();
}

/** The project: the nearest folder upward with a `.git`, else the working directory. */
function projectOf(cwd) {
	for (let dir = cwd; ; dir = dirname(dir)) {
		if (existsSync(join(dir, ".git"))) return dir;
		if (dirname(dir) === dir) return cwd;
	}
}

function textOf(message) {
	if (typeof message.content === "string") return message.content;
	return (message.content ?? []).filter(part => part.type === "text").map(part => part.text).join("");
}

/** The last couple of exchanges, for the app's optional AI summary. */
function recentMessages(messages) {
	const merged = [];
	for (const message of messages) {
		if (message.role !== "user" && message.role !== "assistant") continue;
		const text = textOf(message).trim();
		if (!text) continue;
		const last = merged.at(-1);
		if (last?.role === message.role) last.text += `\n${text}`;
		else merged.push({ role: message.role, text });
	}
	return merged.slice(-4).map(({ role, text }) => ({ role, text: text.slice(-2000) }));
}

const ENTITIES = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'", nbsp: " " };

function plainText(html) {
	return html
		.replace(/<(svg|script|style)\b[\s\S]*?<\/\1>/gi, "")
		.replace(/<input\b[^>]*type=["']?(radio|checkbox)[^>]*>/gi, "• ")
		.replace(/<li\b[^>]*>/gi, "• ")
		.replace(/\s+/g, " ")
		.replace(/<br\s*\/?>|<\/(p|li|label|legend|h\d|tr|pre|div|option|card)>/gi, "\n")
		.replace(/<[^>]+>/g, "")
		.replace(/&(#x?[\da-f]+|\w+);/gi, (whole, name) => {
			if (name[0] !== "#") return ENTITIES[name.toLowerCase()] ?? whole;
			const code = name[1].toLowerCase() === "x" ? parseInt(name.slice(2), 16) : Number(name.slice(1));
			return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : whole;
		})
		.split("\n").map(line => line.trim()).filter(Boolean).join("\n");
}

/**
 * What an `ask` form says; `text` is all of it but the question and options. `options` only when the whole form is one pick-one question, so that a
 * click on one of them is a complete answer.
 */
export function readForm(html) {
	const names = new Set([...html.matchAll(/<(?:input|select|textarea|card)\b[^>]*\bname=["']?([^"'\s>]+)/gi)].map(m => m[1]));
	const labels = [...html.matchAll(/<label\b[^>]*>([\s\S]*?)<\/label>/gi)].map(m => m[1])
		.filter(label => /<input\b[^>]*type=["']?radio/i.test(label));
	const options = names.size === 1
		? labels.map(label => plainText(label).replace(/^•\s*/, "")).filter(Boolean) : [];
	const legend = plainText(html.match(/<legend\b[^>]*>([\s\S]*?)<\/legend>/i)?.[1] ?? "");
	const question = (options.length && legend) || "OMP has a question for you";
	// The box shows the question and its options by themselves; don't repeat them.
	const rest = !options.length ? html : html.replace(/<(legend|label)\b[^>]*>[\s\S]*?<\/\1>/gi, (whole, tag) =>
		tag.toLowerCase() === "legend" ? "" : /<input\b[^>]*type=["']?radio/i.test(whole) ? "" : whole);
	return { question, options, text: plainText(rest) };
}

export default function mouseAlerts(pi) {
	// Tells the hook exe, which inherits it, to ignore an older hand-made bridge in the same session.
	process.env.MOUSE_ALERTS_OMP = "1";

	/** The session that has an alert or question open, and how to stop waiting for its answer. */
	let waiting;
	/** Open questions and approvals, by tool call or approval id. */
	const open = new Map();

	const from = ctx => {
		const dir = projectOf(ctx.cwd);
		return {
			project: basename(dir),
			project_dir: dir,
			tool: "",
			detail: "",
			session_id: ctx.sessionManager.getSessionId(),
			// Lets the app leave sub-agents alone, unless its settings say otherwise.
			agent_id: ctx.agent.kind === "sub" ? ctx.agent.id : "",
			// What OMP puts in the terminal's tab, so the app can tell when you are already looking at it.
			window_title: ctx.sessionManager.getSessionName() || basename(ctx.cwd),
		};
	};

	const awaitReply = ctx => {
		const session_id = ctx.sessionManager.getSessionId();
		waiting?.stop();
		const wait = { session_id };
		waiting = wait;
		const ask = () => {
			wait.stop = send({ mod: "await_reply", session_id }, answer => {
				if (waiting !== wait) return;
				if (answer?.again) return ask();
				waiting = undefined;
				if (!answer?.reply) return;
				Promise.resolve(pi.sendUserMessage(answer.reply)).catch(() =>
					ctx.ui.notify(`Mouse Alerts couldn't send your reply: ${answer.reply}`, "error"));
			});
		};
		ask();
	};

	/** The alerts of the current session are out of date: stop waiting and take them off the screen. */
	const withdraw = () => {
		if (!waiting) return;
		const { session_id, stop } = waiting;
		waiting = undefined;
		stop();
		send({ mod: "prompted", session_id });
	};

	const hangUp = id => {
		open.get(id)?.();
		open.delete(id);
	};

	pi.on("agent_start", (_event, ctx) => {
		if (ctx.agent.kind === "main") withdraw();
	});

	// Without `willContinue`, the run is over: no retry, background job or sub-agent will wake it.
	pi.on("agent_end", (event, ctx) => {
		if (event.willContinue || ctx.agent.kind !== "main" || !ctx.hasUI) return;
		const last = event.messages.findLast(message => message.role === "assistant");
		if (last?.stopReason === "aborted") return; // you stopped it yourself
		send({
			...from(ctx),
			kind: "notification",
			summary: "OMP is waiting for you",
			last_message: last?.stopReason === "error"
				? `OMP stopped with an error: ${last.errorMessage ?? "unknown"}` : last ? textOf(last) : "",
			recent_messages: recentMessages(event.messages),
			can_reply: true,
		});
		awaitReply(ctx);
	});

	pi.on("tool_call", (event, ctx) => {
		if (event.toolName !== "ask" || ctx.agent.kind !== "main" || !ctx.hasUI) return;
		// An error here would block the tool, so nothing in it may throw.
		try {
			const form = readForm(String(event.input?.html ?? ""));
			open.set(event.toolCallId, send({
				...from(ctx),
				kind: "question",
				tool: "AskUserQuestion",
				summary: form.question,
				detail: form.text,
				options: form.options.map(label => ({ label, description: "" })),
				can_reply: true,
			}));
			// OMP closes the form when a message arrives, and reads that as the answer.
			awaitReply(ctx);
		} catch (error) {
			pi.logger.warn("Mouse Alerts could not show a question", { error: String(error) });
		}
	});
	pi.on("tool_result", event => {
		if (!open.has(event.toolCallId)) return;
		hangUp(event.toolCallId);
		waiting?.stop();
		waiting = undefined;
	});

	pi.on("tool_approval_requested", (event, ctx) => {
		const { shellCommand, full } = event.prompt;
		const request = {
			...from(ctx),
			tool: shellCommand ? "Bash" : event.toolName,
			summary: `${event.toolName} needs your OK`,
			detail: shellCommand ?? full,
		};
		if (!ctx.hasUI) return;
		// Some approvals OMP only takes in its own window: say so, without buttons that can't work.
		if (!event.answerable) return void send({ ...request, kind: "notification" });
		open.set(event.approvalId, send({ ...request, kind: "approval" }, answer => {
			open.delete(event.approvalId);
			if (answer?.decision === "allow") ctx.resolveToolApproval(event.approvalId, "once");
			else if (answer?.decision === "deny") ctx.resolveToolApproval(event.approvalId, "deny");
		}));
	});
	pi.on("tool_approval_resolved", event => hangUp(event.approvalId));

	const leave = () => {
		withdraw();
		for (const id of [...open.keys()]) hangUp(id);
	};
	pi.on("session_switch", leave);
	pi.on("session_shutdown", leave);
}
