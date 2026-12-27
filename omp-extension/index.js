// Installed by Mouse Alerts (Settings > General > OMP integration), which overwrites this file when
// it updates. Shows a box at the mouse when OMP is done, asks a question or needs an approval, and
// carries the answer back. Everything goes to the Mouse Alerts app on this PC, over a named pipe.
import { connect } from "node:net";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, extname, isAbsolute, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const PIPE = "\\\\.\\pipe\\mouse-alerts";
/** Two agents can knock in the instant before the app has its next pipe instance up. */
const BUSY_RETRIES = 20;
/** How often to look whether the app is there, to be able to write to this session from it. */
const LISTEN_AGAIN_MS = 10_000;
/** OMP runs without a terminal, so the app is the only place to answer in. */
const IN_BACKGROUND = process.env.MOUSE_ALERTS_BACKGROUND === "1";
/** This one is the agent for the whole PC: where its notes are. Not for an OMP that it starts. */
const PC_NOTES = process.env.MOUSE_ALERTS_PC;
delete process.env.MOUSE_ALERTS_PC;
/** This one is a lasting agent: where its notes are. */
const NOTES = process.env.MOUSE_ALERTS_NOTES;
delete process.env.MOUSE_ALERTS_NOTES;
const NOTES_CHARS = 8000;
/** Then a question the app lost, because it was restarted, is asked again. */
const ASK_AGAIN_MS = 3000;

/** Like `send`, for something the agent can't go on without. */
function insist(message, answer) {
	if (!IN_BACKGROUND) return send(message, answer);
	let stopped = false;
	let hangUp = () => {};
	let later;
	const ask = () => {
		hangUp = send({ ...message, patient: true }, reply => {
			if (stopped) return;
			if (reply && (reply.answers?.length || reply.decision !== "ask")) return answer(reply);
			later = setTimeout(ask, ASK_AGAIN_MS);
		});
	};
	ask();
	return () => {
		stopped = true;
		clearTimeout(later);
		hangUp();
	};
}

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

const ENTITIES = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'", nbsp: " " };

/** `html` source text with its entities as the characters they stand for. */
function plain(text) {
	return text.replace(/&(#x?[\da-f]+|\w+);/gi, (whole, name) => {
		if (name[0] !== "#") return ENTITIES[name.toLowerCase()] ?? whole;
		const code = name[1].toLowerCase() === "x" ? parseInt(name.slice(2), 16) : Number(name.slice(1));
		return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : whole;
	});
}

/** The same as one readable line. */
const clean = text => plain(text).replace(/\s+/g, " ").trim();

function attribute(attributes, name) {
	for (const [, key, a, b, c] of attributes.matchAll(/([^\s=/"']+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"']+)))?/g)) {
		if (key.toLowerCase() === name) return clean(a ?? b ?? c ?? "");
	}
	return null;
}

/** An inline drawing as a picture, which can't run anything. */
function drawing(svg) {
	const named = /^<svg\b[^>]*\bxmlns=/i.test(svg) ? svg : svg.replace(/^<svg\b/i, '<svg xmlns="http://www.w3.org/2000/svg"');
	return `data:image/svg+xml;base64,${Buffer.from(named).toString("base64")}`;
}

const BLOCKS = /^(p|div|br|hr|li|ul|ol|h\d|pre|table|tr|dt|dd|blockquote|section|details|summary)$/;

/**
 * An `ask` form as a list of questions, plus the text `about` them. Not a full HTML parser: it reads
 * the plain forms OMP asks its model for, and leaves a control it can't place out of the box.
 */
export function readForm(html) {
	const about = [];
	const fields = new Map();
	let pictures = []; // those that came before the control they are about
	let said = []; // lines not yet known to belong to a question
	let line = "";
	let legend;
	let label, select, option, card, textarea, sides, own;
	let seen = ""; // what the first picture on a card shows, for one without words
	let pre = false;

	const endLine = () => {
		const text = clean(line);
		line = "";
		if (text && text !== "•") said.push(text);
	};
	const field = (name, own = "") => {
		let known = fields.get(name);
		if (known) return known;
		endLine();
		// In a fieldset everything above the control is about it; elsewhere only a line right above.
		const inGroup = legend !== undefined;
		const lines = inGroup ? [legend, ...said] : own ? [] : said.splice(-1);
		if (!inGroup) about.push(...said);
		said = [];
		if (inGroup) legend = "";
		known = { question: [...lines, own].filter(Boolean).join("\n"), options: [], multi_select: false, selected: [], value: "", pictures };
		pictures = [];
		fields.set(name, known);
		return known;
	};
	const pick = (known, text, chosen) => {
		if (!text) return;
		if (chosen) known.selected.push(known.options.length);
		known.options.push({ label: text, description: "" });
	};
	const endOption = () => {
		if (option && attribute(option.at, "value") !== "" && attribute(option.at, "disabled") === null) {
			pick(select, clean(option.text), attribute(option.at, "selected") !== null);
		}
		option = undefined;
	};

	const source = html
		.replace(/<!--[\s\S]*?-->|<(script|style)\b[\s\S]*?<\/\1>/gi, "")
		.replace(/<svg\b[\s\S]*?<\/svg>/gi, svg => `<img src="${drawing(svg)}">`)
		.replace(/<pre\b[^>]*\bmermaid\b[^>]*>([\s\S]*?)<\/pre>/gi, (_, words) =>
			`<img src="data:text/x-mermaid;base64,${Buffer.from(plain(words).trim()).toString("base64")}">`); // the page draws it: `diagram.ts`
	const token = /<(\/?)([a-z][\w-]*)((?:"[^"]*"|'[^']*'|[^'">])*)>|[^<]+|</gi;
	for (const [text, close, tagName, at] of source.matchAll(token)) {
		const tag = tagName?.toLowerCase();
		if (textarea && tag !== "textarea") {
			textarea.value += text;
		} else if (!tag) {
			if (option) option.text += text;
			else if (select) continue;
			else if (label) label.text += text;
			else if (pre) for (const [i, part] of text.split("\n").entries()) { if (i) endLine(); line += part; }
			else line += text;
		} else if (BLOCKS.test(tag)) {
			if (label) {
				label.text += " ";
				continue;
			}
			endLine();
			if (tag === "li" && !close) line = "• ";
			if (tag === "pre") pre = !close;
		} else if (tag === "td" || tag === "th") {
			line += " ";
		} else if (tag === "fieldset") {
			endLine();
			about.push(...said);
			said = [];
			legend = close ? undefined : "";
		} else if (tag === "legend") {
			if (close) legend = clean(line);
			else endLine();
			if (close) line = "";
		} else if (tag === "label") {
			if (!close) {
				endLine();
				label = { text: "" };
			} else if (label) {
				const words = clean(label.text);
				if (label.pick) pick(label.pick, words, label.chosen);
				else if (label.input) label.input.question = [label.input.question, words].filter(Boolean).join("\n");
				else if (words) said.push(words);
				label = undefined;
			}
		} else if (tag === "img" && !label) {
			const from = attribute(at, "src");
			if (from) pictures.push(from);
			seen ||= attribute(at, "alt") ?? "";
		} else if (tag === "input") {
			const name = attribute(at, "name");
			const type = attribute(at, "type")?.toLowerCase() || "text";
			if (!name || /^(hidden|submit|button|reset|image|file)$/.test(type)) continue;
			if (type === "radio" || type === "checkbox") {
				const known = field(name);
				if (type === "checkbox") known.multi_select = true;
				const chosen = attribute(at, "checked") !== null;
				if (label) Object.assign(label, { pick: known, chosen });
				else pick(known, attribute(at, "value"), chosen);
			} else {
				const known = label ? field(name, clean(label.text)) : field(name);
				known.value = attribute(at, "value") ?? "";
				if (label) Object.assign(label, { input: known, text: "" });
			}
		} else if (tag === "textarea") {
			if (close) {
				if (textarea) textarea.value = textarea.value.trim();
				textarea = undefined;
				continue;
			}
			const name = attribute(at, "name");
			if (!name) continue;
			textarea = label ? field(name, clean(label.text)) : field(name);
			if (label) Object.assign(label, { input: textarea, text: "" });
		} else if (tag === "select") {
			endOption();
			const name = !close && attribute(at, "name");
			select = name ? (label ? field(name, clean(label.text)) : field(name)) : undefined;
			if (!select) continue;
			select.multi_select = attribute(at, "multiple") !== null;
			if (label) Object.assign(label, { input: select, text: "" });
		} else if (tag === "option") {
			endOption();
			if (!close && select) option = { at, text: "" };
		} else if (tag === "booldeck") {
			sides = [attribute(at, "yes") || "Yes", attribute(at, "no") || "No"];
		} else if (tag === "card") {
			endLine();
			if (!close) {
				about.push(...said);
				card = attribute(at, "name");
				own = [attribute(at, "yes"), attribute(at, "no")];
				seen = "";
			} else if (card) {
				const options = (sides ?? ["Yes", "No"]).map((side, i) => ({ label: own[i] || side, description: "" }));
				fields.set(card, { question: said.join("\n") || seen, options, multi_select: false, selected: [], value: "", pictures, card: true });
				pictures = [];
			}
			said = [];
		}
	}
	endLine();
	about.push(...said);

	const questions = [...fields].map(([name, known]) => {
		// One lone checkbox is a yes-or-no question.
		if (known.multi_select && known.options.length === 1) {
			known.question = [known.question, known.options[0].label].filter(Boolean).join("\n");
			known.options = [{ label: "Yes", description: "" }, { label: "No", description: "" }];
			known.multi_select = false;
			known.selected = [known.selected.length ? 0 : 1];
		}
		known.question ||= name;
		return known;
	});
	if (!questions.length) {
		questions.push({ question: "Your answer", options: [], multi_select: false, selected: [], value: "", pictures: [] });
	}
	questions.at(-1).pictures.push(...pictures); // some came after the last control
	return { about: about.join("\n"), questions };
}

/** What to tell the agent: just the answer, or each one with its question. */
export function answerText(questions, answers) {
	if (answers.length === 1) return answers[0];
	return answers.map((answer, i) => `${questions[i].question.split("\n")[0]}: ${answer}`).join("\n");
}

/** What the box needs of the agent's messages, or null when you turned that off. */
const RULE = "__MOUSE_ALERTS_RULE__";
const RULE_TYPE = "mouse-alerts.rule";
/** How to share the PC with other agents, or null when you turned that off. For sub-agents too. */
const JOBS = "__MOUSE_ALERTS_JOBS__";
/** OMP refuses a command whose check takes 30 s, so the app answers before, and this gives up in time. */
const HOLD_SECS = 20;
const HOLD_LIMIT_MS = 25_000;
/** A change to a file waits no longer than this for the app. */
const FILES_LIMIT_MS = 2000;

/** Whether the model can still see the rule: it was sent, and not compacted away since. */
export function knowsRule(entries) {
	const last = entries.findLast(entry =>
		entry.type === "compaction" || (entry.type === "custom_message" && entry.customType === RULE_TYPE));
	return last?.type === "custom_message";
}

/** Where OMP keeps its guesses at your next message, next to the folder this is installed in. */
const HISTORY = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "history.db");
/** Not written into the import: our tests don't run in Bun. */
const SQLITE = "bun:sqlite";
const GUESS_EVERY_MS = 300;
/** OMP gives up on a guess after 15 s, unless told otherwise. */
const GUESS_FOR_MS = 16_000;

/**
 * Pass on OMP's next guess in this session. It has already made it, for the ghost text in its own
 * composer, so this costs nothing. OMP has no event for it: this reads its database, and quietly
 * does without if that ever changes. Returns how to stop looking.
 */
function watchForGuess(session_id, found) {
	let db, timer;
	let stopped = false;
	const stop = () => {
		stopped = true;
		clearInterval(timer);
		timer = undefined;
		db?.close();
		db = undefined;
	};
	const start = async () => {
		const { Database } = await import(/* @vite-ignore */ SQLITE);
		if (stopped) return;
		db = new Database(HISTORY, { readonly: true });
		const { last } = db.query("SELECT max(id) AS last FROM composer_prediction_offers").get();
		const next = db.query("SELECT text FROM composer_prediction_offers WHERE session_id = ? AND id > ? ORDER BY id LIMIT 1");
		const until = Date.now() + GUESS_FOR_MS;
		timer = setInterval(() => {
			try {
				const guess = next.get(session_id, last ?? 0);
				if (guess) found(guess.text);
				if (guess || Date.now() > until) stop();
			} catch {
				stop();
			}
		}, GUESS_EVERY_MS);
		timer.unref?.();
	};
	start().catch(stop);
	return stop;
}

const PICTURE_TYPES = { ".png": "image/png", ".jpg": "image/jpeg", ".gif": "image/gif", ".webp": "image/webp" };

/** A message with the pictures at `paths` in it. */
export function withPictures(text, paths) {
	return [
		...(text ? [{ type: "text", text }] : []),
		...paths.map(path => ({
			type: "image",
			data: readFileSync(path).toString("base64"),
			mimeType: PICTURE_TYPES[extname(path)],
		})),
	];
}

/** The agent of `session` in the app's list, or undefined when it isn't open. */
export function openAgent(file, session) {
	try {
		return JSON.parse(readFileSync(file, "utf8")).find(agent => agent.session === session);
	} catch {
		return undefined;
	}
}

/** The files in `project` that a call of `tool` changes, given from there. */
export function filesOf(tool, input, cwd, project) {
	let paths = [];
	if (tool === "write") paths = [input?.path];
	else if (tool === "edit") {
		const patch = String(input?.input ?? "").matchAll(/^(?:@@\u200b?:open|\*\*\* (?:Update|Add|Delete) File:) +(.+)$/gm);
		paths = [input?.path, ...Array.from(patch, match => match[1].trim())];
	}
	const inside = paths.filter(path => typeof path === "string" && path && !path.includes("://"))
		.map(path => relative(project, resolve(cwd, path)))
		.filter(path => path && !path.startsWith("..") && !isAbsolute(path)).map(path => path.replaceAll("\\", "/"));
	return [...new Set(inside)];
}

/** What only the agent for the whole PC can do. */
function addPcTools(pi, choose) {
	const z = pi.zod;
	const agents = join(dirname(PC_NOTES), "..", "agents.json");
	pi.registerTool({
		name: "tell_agent",
		label: "Message another chat",
		description: "Send a message to another agent that is open on this PC, as if the user typed it in that chat. The user is asked first.",
		parameters: z.object({
			session: z.string().describe("Its `session` in agents.json"),
			text: z.string().describe("What to say; it doesn't know this chat, so say all it needs"),
		}),
		approval: "write",
		formatApprovalDetails: ({ session, text }) => {
			const agent = openAgent(agents, session);
			return [`To: ${agent ? [agent.project, agent.title].filter(Boolean).join(", ") : "a chat that isn't open"}`, String(text)];
		},
		async execute(_id, { session, text }, _signal, _onUpdate, ctx) {
			if (session === ctx.sessionManager.getSessionId()) return said("That is this chat.", true);
			if (!openAgent(agents, session)) return said("That chat isn't open. Read agents.json again.", true);
			const message = `From the user's assistant for this PC, with the user's OK:\n\n${text}`;
			const told = await new Promise(done => send({ mod: "tell", session_id: session, text: message }, done));
			if (!told) return said("Mouse Alerts didn't answer, so it may not have arrived.", true);
			return told.error ? said(`Not sent: ${told.error}`, true) : said("Sent. The answer comes in that chat.");
		},
	});
	pi.registerTool({
		name: "start_project",
		loadMode: "essential", // as a command in bash it would be cut off while the user thinks
		label: "Start a project",
		description: "Start on something in a chat of its own, in a new project or one that exists: the user sees a card with the folder and the task, may change them, and clicks Start. "
			+ "Then the folder is made if it is a new project, and an agent there begins on the task at once. Use it whenever the user wants something made or done in a new project or a new chat. "
			+ "The card asks, so don't ask first yourself, unless you can't tell what they want.",
		parameters: z.object({
			folder: z.string().describe("Full path of the project's folder. For a new one: next to the user's other projects, with a short name in plain words"),
			is_new: z.boolean().describe("Whether this is a new project, whose folder is made first"),
			task: z.string().describe("The first message to the agent there, as the user would write it: all they said they want, and what you know that it needs. It hasn't read this chat. Don't add wishes they didn't have"),
			...runsIn(z, "what the user set for it"),
		}),
		approval: "read", // the card asks
		async execute(id, { folder, is_new, task, ...wants }, signal, _onUpdate, ctx) {
			const runs = runsOf(wants, ctx, { model: "default", level: "default" });
			if (!isAbsolute(folder)) return said("That isn't a full path.", true);
			if (is_new && existsSync(folder)) return said("That folder exists already. Pick another name, or use is_new: false to work in it.", true);
			if (!is_new && !existsSync(folder)) return said("That folder doesn't exist. Look for the right one, or use is_new: true.", true);
			folder = resolve(folder); // it may write some of the slashes the other way
			const NO = "Not now";
			const name = basename(folder);
			const choice = await choose(ctx, id, signal, {
				tool: "start", summary: is_new ? "Start this new project?" : `Start a new chat in ${name}?`, start: { folder, is_new, task, ...runs },
				questions: [{
					question: [`${is_new ? "Start the new project" : "Start a new chat in"} ${name}?`, folder, runsAs(runs), task].filter(Boolean).join("\n"),
					options: [{ label: "Start", description: "" }, { label: NO, description: "" }], multi_select: false, selected: [], value: "",
				}],
			});
			const [answer, ...changed] = choice ?? [];
			if (!answer || answer === NO) return said("The user didn't start it. Nothing was made. Leave it there, or ask what they'd rather have.");
			if (answer !== "start" && answer !== "Start") return said(`Not started yet. The user says: ${answer}`);
			const [where = folder, what = task, program = runs.program, model = runs.model, level = runs.level] = changed;
			const told = await new Promise(done => send({ mod: "open_chat", folder: where, program, model, level, task: what, is_new }, done));
			if (!told) return said("Mouse Alerts didn't answer, so it may not have started.", true);
			if (told.error) return said(`Not started: ${told.error}`, true);
			return said(`Started in ${where}. Its session: ${told.text}\nIt works on this in its own chat, whose bubble the user sees at the screen edge: ${what}\nThat work is its own now, so do none of it here. Tell the user in one short sentence.`);
		},
	});
	pi.registerTool({
		name: "open_chat",
		loadMode: "essential",
		label: "Open a chat",
		description: "Open a chat with an agent in a folder: its bubble appears at the screen edge. It says hello, and then does nothing until someone writes to it. With `session`, go on with an earlier chat of that folder.",
		parameters: z.object({
			folder: z.string().describe("Full path of the project's folder"),
			program: z.enum(["omp", "antigravity", "claude", "codex", "opencode"]).optional().describe("omp unless the user names another"),
			role: z.enum(["", "lead", "planner", "fixer", "reviewer"]).optional().describe("Only when the user asks for one"),
			session: z.string().optional(),
		}),
		approval: "read", // it only says hello, and the user sees it appear
		async execute(_id, { folder, program = "omp", role = "", session = "" }) {
			const told = await new Promise(done => send({ mod: "open_chat", folder, program, role, session }, done));
			if (!told) return said("Mouse Alerts didn't answer.", true);
			if (told.error) return said(`Not opened: ${told.error}`, true);
			return said(`Open. Its session: ${told.text}`);
		},
	});
}

const said = (text, isError = false) => ({ content: [{ type: "text", text }], isError });

/** For the agents that stay when their chat ends. */
function addNotesTool(pi, file) {
	pi.registerTool({
		name: "keep_notes",
		label: "Keep notes",
		description: "Replace your notes, which you get at the start of every new chat.",
		parameters: pi.zod.object({ text: pi.zod.string().describe("All of them: the old ones that still hold, and the new") }),
		approval: "read", // its own file, and nothing else
		async execute(_id, { text }, _signal, _onUpdate, ctx) {
			if (ctx.agent?.kind === "sub") return said("Only the main agent can. Give it your result.", true);
			if (text.length > NOTES_CHARS) return said(`Too long: at most ${NOTES_CHARS} characters.`, true);
			writeFileSync(file, `${text.trim()}\n`);
			return said("Kept.");
		},
	});
}

/** To another agent of the project, also one that sleeps or runs in another program. */
function addMessageTool(pi) {
	const z = pi.zod;
	pi.registerTool({
		name: "message_agent",
		loadMode: "essential", // a command in bash would trip over the quotes in a longer text
		label: "Message an agent",
		description: "Write to another agent of this project that has a chat of its own. It reads it at once, and wakes up for it if it sleeps. "
			+ "Use it to ask it something, pass on work, or report to the one that gave you yours; not for small talk or a thank-you, and not for your own sub-agents. "
			+ "What you write in your own chat is for the user and reaches no agent.",
		parameters: z.object({
			to: z.string().describe("Its name, or several with commas. If there is none like that you get the names"),
			text: z.string().describe("What it has to know or do. It hasn't read this chat"),
			later: z.boolean().optional().describe("It needn't wake up for this: it reads it when it works next"),
		}),
		approval: "read", // the user sees it in both chats, and those who read it still ask before they do anything
		async execute(_id, { to, text, later = false }, _signal, _onUpdate, ctx) {
			if (ctx.agent?.kind === "sub") return said("Only the main agent can. Give it your result.", true);
			return tellApp({ mod: "say", session_id: ctx.sessionManager.getSessionId(), to, text, later }, "it may not have been sent");
		},
	});
}

/** The list of what the user asked for in the project; the app keeps it, and shows it. */
function addListTool(pi) {
	const z = pi.zod;
	pi.registerTool({
		name: "asked_list",
		label: "List of requests",
		description: "The list of what the user asked for in this project: who has it and how far it is. The user sees it, and all agents here share it. "
			+ "Add to it, change it, or read it with no items. Mostly the lead keeps it; others keep what they were given right.",
		parameters: z.object({
			items: z.array(z.object({
				id: z.number().int().optional().describe("Its number, to change it. Leave it out to add a new one"),
				text: z.string().optional().describe("What the user wants, short and in their words"),
				who: z.string().optional().describe("Who has it: the name of an agent, or me"),
				state: z.enum(["open", "doing", "asks", "done", "dropped"]).optional().describe("asks: it waits for the user. done: it was checked"),
				note: z.string().optional().describe("How far it is, in a few words"),
			})).optional(),
		}),
		approval: "read", // it only changes that list
		async execute(_id, { items = [] }, _signal, _onUpdate, ctx) {
			if (ctx.agent?.kind === "sub") return said("Only the main agent can. Give it your result.", true);
			return tellApp({ mod: "asked", session_id: ctx.sessionManager.getSessionId(), items }, "the list is as it was");
		},
	});
}

/** Send the app something that it answers in words. `not`: what didn't happen when it doesn't. */
async function tellApp(message, not) {
	const told = await new Promise(done => send(message, done));
	if (!told) return said(`Mouse Alerts didn't answer, so ${not}.`, true);
	return told.error ? said(told.error, true) : said(told.text);
}

/** What a yes to all of `agents` is called. */
const yesTo = agents => (agents.length === 1 ? `Hire ${agents[0].name}` : `Hire all ${agents.length}`);

/** The ways to go on with a plan; the others keep it open. */
const PLAN_WAYS = ["execute", "compact", "keep"];

/** A question with these answers to pick from. */
const pickOne = (question, ...labels) =>
	({ question, options: labels.map(label => ({ label, description: "" })), multi_select: false, selected: [], value: "" });

const PROGRAMS = ["omp", "claude", "codex", "opencode", "antigravity"];

/** What a new agent or chat runs in, as parameters of a tool. `own`: what it is when the user names nothing. */
const runsIn = (z, own) => ({
	program: z.enum(PROGRAMS).optional().describe("What it runs in, only when the user names one. Else omp"),
	model: z.string().optional().describe(`Only when the user names one, as they said it, like opus 5.6. Else it is ${own}`),
	thinking: z.string().optional().describe(`How hard it thinks: low, medium, high, xhigh or max, only when the user says so. Else it is ${own}`),
});

/**
 * What it runs in, from what the agent gave. What is left empty the app fills in. `own`: the model and level to use else.
 * Throws when OMP has no such model.
 */
export function runsOf({ program = "omp", model, thinking }, ctx, own) {
	const level = thinking?.trim().toLowerCase();
	if (program !== "omp") return { program, model: model ?? "", level: level ?? "" };
	const found = model && ctx.models.resolve(model);
	if (model && !found) throw new Error(`OMP has no model ${model}. \`omp models find ${model}\` looks for ones like it.`);
	return { program, model: found ? `${found.provider}/${found.id}` : own.model, level: level || own.level };
}

/** The same in words, for the alert at the mouse. */
const runsAs = ({ program, model, level }) => ["omp", ""].includes(program) && !model ? "" : `Runs in ${[program, model, level].filter(w => w && w !== "default").join(", ")}`;

/** Whom to hire, with what the user changed on the card; undefined when they said something else. */
export function hired(agents, answers) {
	if (answers[0] === yesTo(agents)) return agents;
	if (answers[0] !== "hire") return undefined;
	return JSON.parse(answers[1]).map(({ at, ...now }) => ({ ...now, know: agents[at]?.know ?? "" }));
}

export default function mouseAlerts(pi) {
	if (PC_NOTES) addPcTools(pi, (...about) => choose(...about));
	else {
		addMessageTool(pi);
		addListTool(pi);
	}
	if (PC_NOTES ?? NOTES) addNotesTool(pi, PC_NOTES ?? NOTES);

	// Tells the hook exe, which inherits it, to ignore an older hand-made bridge in the same session.
	process.env.MOUSE_ALERTS_OMP = "1";

	/** The session that has an alert open, and how to stop waiting for its answer. */
	let waiting;
	let stopGuessing = () => {};
	/** Open questions and approvals, by tool call or approval id. */
	const open = new Map();
	/** Those of the main agent, which holds up the session itself. */
	const asking = new Set();
	/** The session in the app's dock, and when we last said something about it. */
	let listed;
	let reportedAt = 0;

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

	const say = async (ctx, text, pictures = []) => {
		try {
			await pi.sendUserMessage(pictures.length ? withPictures(text, pictures) : text);
		} catch {
			ctx.ui.notify(`Mouse Alerts couldn't send your answer: ${text}`, "error");
		}
	};

	/** Use the AI's cache of this chat once, so that its time starts over. Nothing of it ends up in the chat. */
	const warm = async (ctx, session_id) => {
		try {
			const { assistantMessage } = await ctx.runEphemeralTurn({ promptText: "This only keeps the cache warm. Reply with just: ok" });
			const { cacheRead = 0, cacheWrite = 0 } = assistantMessage?.usage ?? {};
			send({ mod: "warmed", session_id, read: cacheRead, written: cacheWrite });
		} catch (error) {
			send({ mod: "warmed", session_id, read: 0, written: 0, error: String(error?.message ?? error) });
		}
	};

	/** The open line for whatever you write to this session in the app's chat window. */
	let line;
	const listen = ctx => {
		if (ctx.agent.kind !== "main" || !ctx.hasUI) return;
		const session_id = ctx.sessionManager.getSessionId();
		if (line?.session_id === session_id) return;
		line?.stop();
		const mine = { session_id };
		line = mine;
		const ask = () => {
			mine.stop = send({ mod: "listen", session_id, warms: !!ctx.runEphemeralTurn }, answer => {
				if (line !== mine) return;
				if (answer?.end) {
					// The app waits for it to be gone, and helps if it isn't.
					ctx.abort();
					ctx.shutdown();
					return;
				}
				if (answer?.warm) warm(ctx, session_id);
				if (answer?.reply || answer?.pictures) say(ctx, answer.reply, answer.pictures);
				if (answer) return ask();
				const later = setTimeout(ask, LISTEN_AGAIN_MS); // the app isn't running, or older
				later.unref?.();
				mine.stop = () => clearTimeout(later);
			});
		};
		ask();
	};

	/** Tell the dock what the session is doing. Messages can overtake each other, so each has its own time. */
	const status = (session_id, state, about = {}) => {
		reportedAt = Math.max(Date.now(), reportedAt + 1);
		send({ mod: "status", session_id, state, at: reportedAt, pid: process.pid, project: "", ...about });
	};
	const goodbye = () => {
		if (listed) status(listed, "gone");
		listed = undefined;
	};
	const report = (ctx, state) => {
		if (ctx.agent.kind !== "main" || !ctx.hasUI) return;
		const { session_id, project, project_dir, window_title: title } = from(ctx);
		if (listed !== session_id) goodbye();
		listed = session_id;
		status(session_id, state, { project, project_dir, title });
	};
	const asks = (ctx, id) => {
		if (ctx.agent.kind !== "main") return;
		asking.add(id);
		report(ctx, "waiting");
	};
	const answered = (ctx, id) => {
		if (asking.delete(id) && !asking.size) report(ctx, "working");
	};

	/** What this chat runs in, for a new one that the user wants nothing special for. */
	const own = ctx => {
		const model = ctx.models.current();
		return { model: model ? `${model.provider}/${model.id}` : "", level: pi.getThinkingLevel() ?? "" };
	};

	/** Show the user a card with `question` in it, and wait for what they choose. */
	const choose = async (ctx, id, signal, question) => {
		asks(ctx, id);
		const answer = await new Promise(done => {
			const hangUp = insist({ ...from(ctx), kind: "question", ...question }, done);
			open.set(id, hangUp);
			signal?.addEventListener("abort", () => { hangUp(); done(); }, { once: true });
		});
		open.delete(id);
		answered(ctx, id);
		return answer?.answers;
	};

	pi.registerTool({
		name: "suggest_agent",
		loadMode: "essential", // as a command in bash it would be cut off while the user thinks
		label: "Suggest agents",
		description: "Offer the user a lasting agent of its own for a part of this project, or a whole team at once: they see one card, may change or leave out any of them, "
			+ "and choose between hiring and keeping the work in this chat. "
			+ "Each gets its own chat and bubble, keeps its job and notes from chat to chat, and you can write to each other. "
			+ "Use it right away when the user asks for an agent, to hire or put someone in charge of something, or to split the project up. "
			+ "Offer it by yourself only when the work will clearly go on for long, or come back often, AND the user will want to talk it through apart from this chat. "
			+ "For anything with a clear end, do the work here, with sub-agents if they help, and don't mention this. When in doubt, don't offer it.",
		parameters: pi.zod.object({
			agents: pi.zod.array(pi.zod.object({
				name: pi.zod.string().describe("One or two words the user would call it by, like Shop"),
				icon: pi.zod.string().describe("One emoji"),
				job: pi.zod.string().describe("What it is in charge of from now on. The first line is a short sentence that says it all; more lines are fine"),
				know: pi.zod.string().describe("What it needs to know from this chat: decisions, where things are, what is open. It hasn't read this chat"),
				leads: pi.zod.boolean().optional().describe("It leads the project from now on. One at most, and only when the user wants that"),
				...runsIn(pi.zod, "the same as yours"),
			})).min(1).max(8),
			why: pi.zod.string().describe("To the user, in a few plain words: why this is better than one chat"),
			...(PC_NOTES && { folder: pi.zod.string().describe("Full path of the project's folder") }),
		}),
		approval: "read", // the card asks
		async execute(id, { agents: wanted, why, folder }, signal, _onUpdate, ctx) {
			if (ctx.agent.kind === "sub") return said("Only the main agent can. Suggest it in your result.", true);
			if (!ctx.hasUI) return said("The user isn't here to choose. Go on with it here.", true);
			const agents = wanted.map(({ program, model, thinking, ...about }) => ({ ...about, ...runsOf({ program, model, thinking }, ctx, own(ctx)) }));
			const KEEP = "Keep it in this chat";
			const yes = yesTo(agents);
			const answers = await choose(ctx, id, signal, {
				tool: "hire", summary: agents.length > 1 ? "This could use a team" : "This could use its own agent",
				hire: { why, team: agents.map(({ know: _, leads = false, ...about }) => ({ ...about, leads })) },
				questions: [pickOne(`${yes}?\n${agents.map(a => [`${a.icon} ${a.name}: ${a.job.split("\n")[0]}`, runsAs(a)].filter(Boolean).join("\n")).join("\n")}\n${why}`, yes, KEEP)],
			}) ?? [];
			const stay = "Go on with it in this chat, with sub-agents if they help. Don't offer an agent for this again unless the user asks.";
			if (!answers[0]) return said(`The user didn't choose. ${stay}`);
			if (answers[0] === KEEP) return said(`The user keeps it here. ${stay}`);
			const team = hired(agents, answers);
			if (!team) return said(`Nobody was hired yet. The user says: ${answers[0]}`);
			const told = await new Promise(done => send({
				mod: "hire_team", session_id: ctx.sessionManager.getSessionId(), folder: folder ?? projectOf(ctx.cwd), agents: team,
			}, done));
			if (!told) return said("Mouse Alerts didn't answer, so nobody was hired.", true);
			if (told.error) return said(`Not hired: ${told.error}`, true);
			return said(`Hired. ${told.text} They know what you passed on. That work is theirs now: leave it alone here, and tell them with message_agent when something you do touches it.`);
		},
	});

	if (!PC_NOTES) {
		pi.registerTool({
			name: "start_chat",
			loadMode: "essential",
			label: "Start a chat for a job",
			description: "Offer the user a chat of its own for one big or long job in this project that has an end: they see a card with the task, may change it, and click Start. "
				+ "It works there on its own, reports to you with a message, and closes some time after it is done. "
				+ "Use it when the user asks for that, or when you lead the project and the job would keep you busy for long. "
				+ "For something small, do it here. For an area that lasts, use suggest_agent.",
			parameters: pi.zod.object({
				title: pi.zod.string().describe("What to call it: two to four words"),
				task: pi.zod.string().describe("All it needs to do the job, as it hasn't read this chat: the goal in the user's words, the files, what is not part of it, where to work, how to check it"),
				...runsIn(pi.zod, "the same as yours"),
			}),
			approval: "read", // the card asks
			async execute(id, { title, task, ...wants }, signal, _onUpdate, ctx) {
				if (ctx.agent.kind === "sub") return said("Only the main agent can. Suggest it in your result.", true);
				if (!ctx.hasUI) return said("The user isn't here to choose. Go on with it here.", true);
				const NO = "Not now";
				const folder = projectOf(ctx.cwd);
				const runs = runsOf(wants, ctx, own(ctx));
				const [answer, , what = task, program = runs.program, model = runs.model, level = runs.level] = await choose(ctx, id, signal, {
					tool: "start", summary: `Start a chat for this: ${title}?`, start: { folder, is_new: false, task, ...runs },
					questions: [pickOne([`Start a chat for ${title}?`, runsAs(runs), task].filter(Boolean).join("\n"), "Start", NO)],
				}) ?? [];
				if (!answer || answer === NO) return said("The user doesn't want a chat for it now. Do it here, or leave it, as they say.");
				if (answer !== "start" && answer !== "Start") return said(`Not started yet. The user says: ${answer}`);
				return tellApp({ mod: "start_chat", session_id: ctx.sessionManager.getSessionId(), folder, title, task: what, program, model, level }, "it may not have started");
			},
		});
		pi.registerTool({
			name: "pass_lead",
			loadMode: "essential",
			label: "Pass on the lead",
			description: "Offer the user to have another lasting agent of this project lead it from now on. They decide. "
				+ "Use it when they ask for that, or when you lead and most of the work is in that agent's area now.",
			parameters: pi.zod.object({
				to: pi.zod.string().describe("Its name"),
				why: pi.zod.string().describe("To the user, in a few plain words"),
			}),
			approval: "read", // the user is asked
			async execute(id, { to, why }, signal, _onUpdate, ctx) {
				if (ctx.agent.kind === "sub") return said("Only the main agent can. Suggest it in your result.", true);
				if (!ctx.hasUI) return said("The user isn't here to choose.", true);
				to = to.replace(/^@/, "");
				const yes = `${to} leads`;
				const [answer] = await choose(ctx, id, signal, {
					tool: "lead", summary: `Should ${to} lead from now on?`,
					questions: [pickOne(`Should ${to} lead this project from now on?\n${why}`, yes, "Leave it as it is")],
				}) ?? [];
				if (answer !== yes) return said(`The lead stays as it is.${answer ? ` The user says: ${answer}` : ""}`);
				return tellApp({ mod: "pass_lead", session_id: ctx.sessionManager.getSessionId(), to }, "the lead stays as it is");
			},
		});
	}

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
				if (answer?.reply || answer?.pictures) say(ctx, answer.reply, answer.pictures);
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

	// A message rather than a change to the system prompt, which would make every request after it
	// pay for the whole conversation again.
	pi.on("before_agent_start", (_event, ctx) => {
		const content = [ctx.agent.kind === "main" && ctx.hasUI && RULE, JOBS].filter(Boolean).join("\n\n");
		if (!content || knowsRule(ctx.sessionManager.getBranch())) return;
		return { message: { customType: RULE_TYPE, content, display: false, attribution: "agent" } };
	});

	// The app knows whether another agent is changing the same file. Whatever goes wrong here, the change goes on.
	pi.on("tool_call", async (event, ctx) => {
		let hangUp = () => {};
		let late;
		try {
			const files = filesOf(event.toolName, event.input, ctx.cwd, projectOf(ctx.cwd));
			if (!files.length) return;
			const told = await new Promise(done => {
				late = setTimeout(done, FILES_LIMIT_MS);
				hangUp = send({ mod: "change", session_id: ctx.sessionManager.getSessionId(), pid: process.pid, files }, done);
			});
			if (told?.error) return { block: true, reason: told.error };
		} catch (error) {
			pi.logger.warn("Mouse Alerts could not ask about a file", { error: String(error) });
		} finally {
			clearTimeout(late);
			hangUp();
		}
	});

	/** The commands the app keeps track of, by tool call. */
	const jobs = new Map();
	// Heavy work waits for its turn. Whatever goes wrong here, the command runs.
	pi.on("tool_call", async (event, ctx) => {
		const command = event.toolName === "bash" ? event.input?.command : undefined;
		if (!JOBS || typeof command !== "string") return;
		let hangUp = () => {};
		let late;
		try {
			const turn = await new Promise(done => {
				late = setTimeout(done, HOLD_LIMIT_MS);
				hangUp = send({
					mod: "job", session_id: ctx.sessionManager.getSessionId(), project: basename(projectOf(ctx.cwd)),
					pid: process.pid, command, wait_secs: HOLD_SECS,
				}, done);
			});
			if (!turn) return;
			if (!turn.go) return { block: true, reason: turn.say };
			if (turn.id) jobs.set(event.toolCallId, turn.id);
			if (turn.say) return { additionalContext: turn.say };
		} catch (error) {
			pi.logger.warn("Mouse Alerts could not ask for a turn", { error: String(error) });
		} finally {
			clearTimeout(late);
			hangUp();
		}
	});
	pi.on("tool_result", event => {
		const id = jobs.get(event.toolCallId);
		// One that went on in the background isn't over: the app sees when its programs are gone.
		if (id && event.details?.async?.state !== "running") send({ mod: "job_done", id });
		jobs.delete(event.toolCallId);
	});

	pi.on("agent_start", (_event, ctx) => {
		if (ctx.agent.kind !== "main") return;
		stopGuessing();
		withdraw();
		asking.clear();
		listen(ctx);
		report(ctx, "working");
	});

	// Without `willContinue`, the run is over: no retry, background job or sub-agent will wake it.
	pi.on("agent_end", (event, ctx) => {
		if (event.willContinue || ctx.agent.kind !== "main" || !ctx.hasUI) return;
		report(ctx, "idle");
		const last = event.messages.findLast(message => message.role === "assistant");
		if (last?.stopReason === "aborted") return; // you stopped it yourself
		send({
			...from(ctx),
			kind: "notification",
			summary: "OMP is waiting for you",
			last_message: last?.stopReason === "error"
				? `OMP stopped with an error: ${last.errorMessage ?? "unknown"}` : last ? textOf(last) : "",
			can_reply: true,
			can_attach: true,
		});
		awaitReply(ctx);
		const session_id = ctx.sessionManager.getSessionId();
		stopGuessing = watchForGuess(session_id, text => send({ mod: "guessed", session_id, text }));
	});

	pi.on("tool_call", (event, ctx) => {
		if (event.toolName !== "ask" || ctx.agent.kind !== "main" || !ctx.hasUI) return;
		// An error here would block the tool, so nothing in it may throw.
		try {
			asks(ctx, event.toolCallId);
			const form = readForm(String(event.input?.html ?? ""));
			open.set(event.toolCallId, insist({
				...from(ctx),
				kind: "question",
				tool: "AskUserQuestion",
				summary: "OMP has a question for you",
				detail: form.about,
				questions: form.questions,
			}, answer => {
				open.delete(event.toolCallId);
				// OMP closes the form when a message arrives, and reads that as the answer.
				if (answer?.answers?.length) say(ctx, answerText(form.questions, answer.answers));
			}));
		} catch (error) {
			pi.logger.warn("Mouse Alerts could not show a question", { error: String(error) });
		}
	});
	pi.on("tool_result", (event, ctx) => {
		hangUp(event.toolCallId);
		answered(ctx, event.toolCallId);
	});

	pi.on("tool_approval_requested", (event, ctx) => {
		const { shellCommand, full } = event.prompt;
		const request = {
			...from(ctx),
			tool: shellCommand ? "Bash" : event.toolName,
			summary: `${event.toolName} needs your OK`,
			detail: shellCommand ?? full,
			for_session: event.prompt.session ?? "",
			takes_reason: true,
			step: event.toolCallId ?? "",
		};
		if (!ctx.hasUI) return;
		asks(ctx, event.approvalId);
		// Some approvals OMP only takes in its own window: say so, without buttons that can't work.
		if (!event.answerable) return IN_BACKGROUND ? undefined : void send({ ...request, kind: "notification" }); // the app asks it itself
		open.set(event.approvalId, insist({ ...request, kind: "approval" }, answer => {
			open.delete(event.approvalId);
			if (answer?.decision === "allow") ctx.resolveToolApproval(event.approvalId, answer.answers?.[0] === "session" ? "session" : "once");
			else if (answer?.decision === "deny") {
				ctx.resolveToolApproval(event.approvalId, "deny");
				// OMP takes only a yes or a no there, so the reason follows as a message.
				const why = answer.answers?.[0]?.trim();
				if (why) say(ctx, `I said no to this: ${request.summary}\n\n${why}`);
			}
		}));
	});
	pi.on("tool_approval_resolved", (event, ctx) => {
		hangUp(event.approvalId);
		answered(ctx, event.approvalId);
	});

	// In a chat without a terminal the app asks that itself. An older OMP has no such event.
	pi.on("plan_review_requested", (event, ctx) => {
		if (!ctx.hasUI || !ctx.resolvePlanReview) return;
		try {
			const { reviewId, title, planContent } = event;
			const ways = event.options.filter(option => !option.disabled && PLAN_WAYS.includes(option.id));
			asks(ctx, reviewId);
			open.set(reviewId, insist({
				...from(ctx), kind: "question", tool: "Plan", summary: "OMP wants to start on its plan", detail: planContent, plan: true,
				questions: [pickOne(`Start on this plan?${title ? ` ${title}` : ""}\nOr write what should be different.`, ...ways.map(way => way.label))],
			}, answer => {
				open.delete(reviewId);
				const words = answer?.answers?.[0];
				if (!words) return;
				const way = ways.find(way => way.label === words);
				if (way) ctx.resolvePlanReview(reviewId, way.id);
				else ctx.resolvePlanReview(reviewId, "refine", { feedback: words });
			}));
		} catch (error) {
			pi.logger.warn("Mouse Alerts could not show a plan", { error: String(error) });
		}
	});
	pi.on("plan_review_resolved", (event, ctx) => {
		hangUp(event.reviewId);
		answered(ctx, event.reviewId);
	});

	const leave = () => {
		withdraw();
		for (const id of [...open.keys()]) hangUp(id);
		asking.clear();
		const old = line;
		line = undefined;
		old?.stop();
		goodbye();
	};
	pi.on("session_start", (_event, ctx) => {
		listen(ctx);
		// The app started this one with instructions: it says hello, rather than leave you with an empty chat.
		const opener = process.env.MOUSE_ALERTS_OPENER;
		delete process.env.MOUSE_ALERTS_OPENER; // not for an OMP that this one starts
		if (!opener || ctx.agent.kind !== "main") return;
		pi.sendMessage({ customType: "mouse-alerts.opener", content: opener, display: false, attribution: "agent" }, { triggerTurn: true });
	});
	pi.on("session_switch", (_event, ctx) => {
		leave();
		listen(ctx);
	});
	pi.on("session_shutdown", leave);
}
