import type { Token, Tokens } from "marked";
import { parse } from "./markdown";

/**
 * What an agent's message says, and what it asks, read from how agents write: the outcome comes
 * first, and the question, or a list of choices, comes last. No AI, so it is instant.
 */
export type Gist = {
  /** The outcome in a few words; undefined for a message short enough to just read. */
  headline?: string;
  /** Answers the message itself offers, ready to send. */
  answers: string[];
  /** It ends by asking for a go-ahead, or something else that "yes" or "no" answers. */
  asks?: "go-ahead" | "yes-no";
  /** The question it ends with. */
  question?: string;
};

/** Up to here a message mostly fits the box, where a headline would only repeat its first line. */
const SHORT = 700;
const HEADLINE = 90;
const TERSE = 25;
/** How far from the end a question still counts as what the message is asking. */
const END_BLOCKS = 6;
const MAX_ANSWERS = 6;
const MAX_ANSWER = 60;

export function gist(message: string): Gist {
  const blocks = parse(message).filter((t) => t.type !== "space" && t.type !== "hr");
  const asked = lastQuestion(blocks);
  const choices = listed(blocks);
  const either = !choices.length && asked ? eitherOr(asked) : [];
  return {
    headline: message.trim().length < SHORT ? undefined : headline(blocks),
    answers: [...new Set([...choices, ...either, ...quoted(blocks.slice(-3))])].slice(0, MAX_ANSWERS),
    asks: !choices.length && !either.length && asked ? asks(asked) : undefined,
    question: asked,
  };
}

/** The words of a token, without its formatting. */
function words(token: Token): string {
  const t = token as Tokens.Generic;
  if (t.type === "br") return " ";
  if (t.type === "image" || t.type === "html" || t.type === "checkbox") return "";
  return t.tokens ? t.tokens.map(words).join("") : String(t.text ?? "");
}

const tidy = (text: string) => text.replace(/\s+/g, " ").trim();

/** The first paragraph of `message`, without its formatting. */
export function opening(message: string): string {
  return parse(message).filter((t) => t.type === "paragraph").map((t) => tidy(words(t))).find(Boolean) ?? "";
}

/** The outcome of `message` in a few words, however short it is. */
export function outcome(message: string): string | undefined {
  return headline(parse(message));
}

function headline(blocks: Token[]): string | undefined {
  const first = blocks.find((t) => t.type === "paragraph" && tidy(words(t)));
  if (!first) return undefined;
  const text = tidy(words(first));
  const sentence = text.match(/^.*?[.!?](?=\s|$)/)?.[0] ?? text;
  if (sentence.length < TERSE) { // "Both are in." says little by itself
    const more = text.match(/^.*?[.!?]\s.*?[.!?](?=\s|$)/)?.[0];
    if (more && more.length <= HEADLINE) return more.replace(/\.$/, "");
  }
  if (sentence.length <= HEADLINE) return sentence.replace(/[.:]$/, "");
  // Too long: stop at the last pause that fits, else at a word.
  const start = sentence.slice(0, HEADLINE);
  const strong = Math.max(...[": ", "; ", " ("].map((p) => start.lastIndexOf(p)));
  const pause = strong > 25 ? strong : start.lastIndexOf(", ");
  return pause > 25 ? start.slice(0, pause) : `${start.slice(0, start.lastIndexOf(" "))}…`;
}

const CHOOSE = /\b(?:which|pick|choose|closest|your options|options are)\b[^.?!]*:\s*$/i;

/** The choices of a list that a question leads into, unless the message goes on to ask something else. */
function listed(blocks: Token[]): string[] {
  for (let i = blocks.length - 1; i > 0 && i >= blocks.length - END_BLOCKS; i--) {
    const block = blocks[i];
    if (block.type === "list") {
      const lead = tidy(words(blocks[i - 1]));
      const list = block as Tokens.List;
      return lead.endsWith("?") || (list.ordered && CHOOSE.test(lead)) ? choices(list) : [];
    }
    if (words(block).includes("?")) return [];
  }
  return [];
}

/** What it says you can say: just say "publish it", or tell me "wider" or "taller". */
function quoted(blocks: Token[]): string[] {
  return blocks.filter((b) => b.type === "paragraph").flatMap((block) =>
    [...words(block).matchAll(/(\S+\s+)?\b(?:say|tell me|reply|reply with|answer with|type)[ :]+((?:["“][^"“”\n]{2,60}["”](?:,? (?:or|and) |, )?)+)/gi)]
      .filter(([, before]) => !/^(?:i|they|he|it|could|would|should|to|not|never|\w+n['’]t)\s/i.test(before ?? ""))
      .flatMap(([, , said]) => [...said.matchAll(/["“]([^"“”]+)["”]/g)].map(([, one]) => one.replace(/[.,]$/, ""))));
}

function choices(list: Tokens.List): string[] {
  if (list.items.length < 2 || list.items.length > MAX_ANSWERS) return [];
  return list.items.map((item, i) => {
    const inline = (item.tokens.find((t) => t.type === "text" || t.type === "paragraph") as Tokens.Generic)?.tokens ?? [];
    const bold = inline[0]?.type === "strong" ? tidy(words(inline[0])) : "";
    const label = shorten((bold || tidy(inline.map(words).join("")).split(/[:.;(]\s|\s[—–-]\s|\?$/)[0]).replace(/[:.,;]$/, ""));
    return list.ordered ? `${Number(list.start || 1) + i}. ${label}` : label;
  });
}

function shorten(text: string): string {
  return text.length <= MAX_ANSWER ? text : `${text.slice(0, text.lastIndexOf(" ", MAX_ANSWER))}…`;
}

/** The last question in the message, if it is near enough to the end to be what is being asked. */
function lastQuestion(blocks: Token[]): string | undefined {
  for (const block of blocks.slice(-3).reverse()) {
    if (block.type !== "paragraph" && block.type !== "heading") continue;
    const questions = tidy(words(block)).match(/[^.!?]+\?(?=\s|$)/g);
    if (questions) return tidy(questions[questions.length - 1]);
  }
  return undefined;
}

const LEAD = /^(?:(?:so|ok|okay|then|now|next|and|also|or|if so|if not|otherwise)\b,?\s*)+/i;

function asks(question: string): Gist["asks"] {
  const q = question.replace(LEAD, "");
  if (/\bor\b(?! not)/i.test(q)) return undefined;
  if (/^(?:(?:should|shall|can|could|may) i|(?:do you )?want (?:me|it|that|this|them|to)|would you like me|ready for me|ok(?:ay)? (?:to|if))\b/i.test(q)) return "go-ahead";
  return /^(?:(?:should|shall|can|could|do|did) we|(?:do|would|did|are|can|could|will|have) you|ready|good to|sounds?|is|are|was|were|does|did|has|do)\b/i
    .test(q) ? "yes-no" : undefined;
}

/** "Should I fix it first, or publish now?" as its answers. */
function eitherOr(question: string): string[] {
  const parts = question.replace(LEAD, "").match(
    /^(?:should (?:i|we)|shall (?:i|we)|do you want|would you (?:like|prefer|rather)|do you prefer|want)\s+(?:me to |to |it |that )?(.+?),? or (?:should (?:i|we) |shall (?:i|we) |would you (?:rather|prefer) |do you want )?(?:me to |to )?(.+)\?$/i);
  if (!parts) return [];
  const listedFirst = parts[1].split(", ");
  const all = [...(listedFirst.every((p) => p.split(" ").length <= 3) ? listedFirst : [parts[1]]), parts[2]];
  if (all.some((p) => p.split(" ").length > 9 || /\bor\b|^(?:not|no)\b|^(?:would|have|has|should|is|are|does|can|will)\b|, and (?:do|is|are|should)\b|something else/i.test(p))) return [];
  return all.map((p) => p[0].toUpperCase() + p.slice(1));
}

const GO_AHEAD = ["Yes, go ahead", "Not yet"];
const YES_NO = ["Yes", "No"];

/**
 * One-click answers for `message`: what it offers itself, then the user's own quick replies when one of
 * their phrases is in it, or else ones that fit how it ends. `isDefault`: `quick` matched no phrase.
 */
export function answersFor(message: string, quick: string[], isDefault: boolean): string[] {
  const { answers, asks } = gist(message);
  const fitting = !isDefault ? quick
    : asks === "go-ahead" ? GO_AHEAD : asks === "yes-no" ? YES_NO : answers.length ? [] : quick;
  return [...new Set([...answers, ...fitting])];
}
