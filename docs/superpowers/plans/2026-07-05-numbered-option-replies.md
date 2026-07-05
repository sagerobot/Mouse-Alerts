# Deterministic Numbered-Option Replies Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** When Claude's last message ends with a numbered menu, the Quick Replies palette deterministically offers those options as replies — options first, rule matches after, generic defaults suppressed.

**Architecture:** A pure `extract_numbered_options` function in `crates/classify/src/lib.rs` (fence-stripping, contiguous-block grouping, last-valid-block-wins) merged into the existing `resolve_quick_replies`. No files outside `crates/classify` change (plus one CLAUDE.md doc line): the palette renders options as ordinary replies, and `presenter.rs` already passes `resolve_quick_replies` output to `suggest::generate` as `rule_replies`, so the extracted options automatically join the AI prompt hint and the near-duplicate exclude filter.

**Tech Stack:** Rust (cargo workspace), plain `cargo test`. No new dependencies.

**Spec:** `docs/superpowers/specs/2026-07-03-numbered-option-replies-design.md`

## Global Constraints

- An option line is: optional leading whitespace, a 1-2 digit number, `.` or `)`, at least one space, then non-empty text.
- A block is valid when it has >= 2 items numbered sequentially starting at 1. The LAST valid block wins.
- Fenced code blocks (``` lines, the fences included) never contribute option lines; an unclosed fence drops the rest of the message.
- Each extracted reply: the full trimmed line, truncated to 80 chars (no ellipsis), at most 9 options.
- Merge order in `resolve_quick_replies`: options first, then rule matches (exact-string deduped against options), `qr.default` only when the combined list is empty.
- Finding nothing = exact current behavior. No config toggle.
- Work happens on the existing branch `feat/numbered-option-replies`.

---

### Task 1: extract_numbered_options + merge into resolve_quick_replies

**Files:**
- Modify: `crates/classify/src/lib.rs` (new fns above `resolve_quick_replies` at line 186; `resolve_quick_replies` body + doc comment; tests in the existing `mod tests`)
- Modify: `CLAUDE.md` (one sentence in the Quick Replies section)
- Test: `crates/classify/src/lib.rs` (`mod tests`)

**Interfaces:**
- Consumes: `QuickReplyConfig` / `QuickReplyRule` (existing), the `qr()` test fixture at `crates/classify/src/lib.rs:504` (default set `["sounds good", "approved"]`, one rule `when_contains: "Subagent-Driven"` → `["1. Subagent"]`).
- Produces: `pub fn extract_numbered_options(last_message: &str) -> Vec<String>`; `resolve_quick_replies` keeps its exact signature `pub fn resolve_quick_replies(last_message: &str, qr: &QuickReplyConfig) -> Vec<String>`. Private helpers `fn option_number(line: &str) -> Option<u32>` and `fn flush_menu_block(current: &mut Vec<(u32, String)>, best: &mut Vec<String>)`.

- [ ] **Step 1: Write the failing tests**

Add to `mod tests` in `crates/classify/src/lib.rs`, after `resolve_unions_and_dedups_multiple_matching_rules` (around line 543):

```rust
    #[test]
    fn extracts_a_numbered_menu() {
        let msg = "Implementation complete. What would you like to do?\n\n1. Merge back to main locally\n2. Push and create a Pull Request\n3. Keep the branch as-is\n4. Discard this work\n\nWhich option?";
        assert_eq!(extract_numbered_options(msg), vec![
            "1. Merge back to main locally",
            "2. Push and create a Pull Request",
            "3. Keep the branch as-is",
            "4. Discard this work",
        ]);
    }

    #[test]
    fn extracts_paren_style_numbering() {
        assert_eq!(extract_numbered_options("Pick:\n1) fast\n2) safe"), vec!["1) fast", "2) safe"]);
    }

    #[test]
    fn ignores_numbered_lines_inside_code_fences() {
        let msg = "Steps I ran:\n```\n1. not an option\n2. also not\n```\nChoose:\n1. yes\n2. no";
        assert_eq!(extract_numbered_options(msg), vec!["1. yes", "2. no"]);
        // An unclosed fence swallows the rest of the message.
        assert!(extract_numbered_options("```\n1. a\n2. b").is_empty());
    }

    #[test]
    fn last_valid_menu_wins_but_not_an_invalid_fragment() {
        // A final menu beats an earlier numbered list in the same message.
        let msg = "What I did:\n1. wrote code\n2. ran tests\n\nNow choose:\n1. commit\n2. wait";
        assert_eq!(extract_numbered_options(msg), vec!["1. commit", "2. wait"]);
        // Wrapped-menu case: the trailing fragment starts at 3 (invalid), so the
        // earlier valid block [1, 2] serves.
        let wrapped = "1. merge\n2. push and create a\nPR with description\n3. keep\n4. discard";
        assert_eq!(extract_numbered_options(wrapped), vec!["1. merge", "2. push and create a"]);
    }

    #[test]
    fn rejects_lone_items_and_non_sequential_lists() {
        assert!(extract_numbered_options("only:\n1. single item").is_empty());
        assert!(extract_numbered_options("2. two\n3. three").is_empty());   // doesn't start at 1
        assert!(extract_numbered_options("1. one\n3. three").is_empty());   // gap
        assert!(extract_numbered_options("no numbers at all").is_empty());
        assert!(extract_numbered_options("").is_empty());
    }

    #[test]
    fn truncates_options_to_80_chars_and_caps_at_nine() {
        let long = format!("1. {}\n2. ok", "x".repeat(120));
        assert_eq!(extract_numbered_options(&long)[0].chars().count(), 80);
        let many: String = (1..=12).map(|i| format!("{i}. option {i}\n")).collect();
        assert_eq!(extract_numbered_options(&many).len(), 9);
    }

    #[test]
    fn resolve_puts_options_before_rule_matches_and_suppresses_defaults() {
        // The menu's first line also matches the "Subagent-Driven" rule, so the rule's
        // response appends AFTER the extracted options.
        let msg = "Choose:\n1. Subagent-Driven development\n2. Inline execution";
        assert_eq!(
            resolve_quick_replies(msg, &qr()),
            vec![
                "1. Subagent-Driven development".to_string(),
                "2. Inline execution".to_string(),
                "1. Subagent".to_string(),
            ]
        );
        // A menu with no rule match: options only — the default set is suppressed.
        assert_eq!(
            resolve_quick_replies("Pick one:\n1. red\n2. blue", &qr()),
            vec!["1. red".to_string(), "2. blue".to_string()]
        );
    }

    #[test]
    fn resolve_dedups_rule_responses_against_extracted_options() {
        let mut q = qr();
        q.rule.push(QuickReplyRule {
            when_contains: "pick".into(),
            responses: vec!["1. red".into(), "go".into()],
        });
        // "1. red" is already present as an extracted option; only "go" appends.
        assert_eq!(
            resolve_quick_replies("Pick:\n1. red\n2. blue", &q),
            vec!["1. red".to_string(), "2. blue".to_string(), "go".to_string()]
        );
    }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p classify`
Expected: COMPILE ERROR — `cannot find function extract_numbered_options` (the resolve tests also reference it transitively through behavior, but the compile failure is the RED gate).

- [ ] **Step 3: Implement extraction and the merge**

In `crates/classify/src/lib.rs`, directly ABOVE the `resolve_quick_replies` doc comment (line 183), insert:

```rust
/// Max options served from one extracted menu.
const MAX_OPTIONS: usize = 9;
/// Max chars per extracted option line (matches the AI-reply cap).
const MAX_OPTION_CHARS: usize = 80;

/// Parse `line` as a numbered option line — optional leading whitespace, a 1-2 digit
/// number, `.` or `)`, at least one whitespace char, then non-empty text — returning
/// the number.
fn option_number(line: &str) -> Option<u32> {
    let s = line.trim_start();
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() || digits.len() > 2 {
        return None;
    }
    let mut rest = s[digits.len()..].chars();
    if !matches!(rest.next(), Some('.') | Some(')')) {
        return None;
    }
    let tail = rest.as_str();
    if !tail.starts_with(|c: char| c.is_whitespace()) || tail.trim().is_empty() {
        return None;
    }
    digits.parse().ok()
}

/// If `current` holds a valid menu (>= 2 items, numbered sequentially from 1), it
/// replaces `best` — later valid blocks win. Always drains `current`.
fn flush_menu_block(current: &mut Vec<(u32, String)>, best: &mut Vec<String>) {
    let valid = current.len() >= 2
        && current.iter().enumerate().all(|(i, (n, _))| *n == i as u32 + 1);
    if valid {
        *best = current.iter().take(MAX_OPTIONS).map(|(_, t)| t.clone()).collect();
    }
    current.clear();
}

/// The numbered options of the LAST valid menu in `last_message`, or empty. Fenced
/// code blocks are stripped (an unclosed fence drops the rest), option lines are
/// grouped into contiguous blocks (any non-option line ends a block), and a block
/// is valid with >= 2 items numbered sequentially from 1. Each option is the full
/// trimmed line ("N. text" as written), truncated to 80 chars, at most 9 per menu.
pub fn extract_numbered_options(last_message: &str) -> Vec<String> {
    let mut best: Vec<String> = Vec::new();
    let mut current: Vec<(u32, String)> = Vec::new();
    let mut in_fence = false;
    for raw in last_message.lines() {
        let line = raw.trim();
        if line.starts_with("```") {
            in_fence = !in_fence;
            flush_menu_block(&mut current, &mut best);
            continue;
        }
        if in_fence {
            continue;
        }
        match option_number(raw) {
            Some(n) => current.push((n, line.chars().take(MAX_OPTION_CHARS).collect())),
            None => flush_menu_block(&mut current, &mut best),
        }
    }
    flush_menu_block(&mut current, &mut best);
    best
}
```

Then replace `resolve_quick_replies` and its doc comment (lines 183-199) with:

```rust
/// Resolve which responses to show. Numbered options extracted from the message come
/// first (they ARE the answer to a menu question); then every rule whose `when_contains`
/// is a case-insensitive substring of `last_message` contributes its `responses`
/// (unioned in rule order, de-duped — extracted options participate in the dedup).
/// `qr.default` is served only when there are neither options nor rule matches.
pub fn resolve_quick_replies(last_message: &str, qr: &QuickReplyConfig) -> Vec<String> {
    let hay = last_message.to_lowercase();
    let mut out: Vec<String> = extract_numbered_options(last_message);
    for rule in &qr.rule {
        if !rule.when_contains.is_empty() && hay.contains(&rule.when_contains.to_lowercase()) {
            for r in &rule.responses {
                if !out.contains(r) {
                    out.push(r.clone());
                }
            }
        }
    }
    if out.is_empty() { qr.default.clone() } else { out }
}
```

(The rule loop and the default fallback are byte-identical to the current code — only the doc comment and `out`'s initializer change.)

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p classify`
Expected: PASS — all 8 new tests plus every pre-existing classify test (the three existing resolve tests use messages with no valid menus, so their behavior is unchanged).

- [ ] **Step 5: Run the full workspace suite**

Run: `cargo test`
Expected: all crates pass (nothing outside classify changed; `presenter.rs` and `palette.rs` consume `resolve_quick_replies` output as an opaque `Vec<String>`).

- [ ] **Step 6: Update CLAUDE.md's Quick Replies description**

In `CLAUDE.md`, find the bullet starting `- Which replies show is decided by \`classify::resolve_quick_replies\`:` and replace its first sentence:

Old:
```
- Which replies show is decided by `classify::resolve_quick_replies`: case-insensitive
  substring rules matched against **Claude's last message**, falling back to a Default set.
```

New:
```
- Which replies show is decided by `classify::resolve_quick_replies`: numbered options
  deterministically extracted from **Claude's last message** (last valid `1./2)`-style menu,
  fences stripped) come first, then case-insensitive substring rules, falling back to a
  Default set only when both are empty.
```

- [ ] **Step 7: Commit**

```bash
git add crates/classify/src/lib.rs CLAUDE.md
git commit -m "feat(classify): serve Claude's numbered options as quick replies

Co-Authored-By: Claude Fable 5 <noreply@anthropic.com>"
```

---

## Manual verification (after implementation)

Not part of the task's pass/fail gate (needs the rebuilt daemon):

1. Rebuild + relaunch per CLAUDE.md (`Get-Process app | Stop-Process -Force`; `cd app && npx tauri build --no-bundle`; `Start-Process "target\release\app.exe"`).
2. Prime the cache with a menu message:
   `powershell -File scripts/trigger-alert.ps1 -Kind notification -LastMessage "Which option?`n1. Merge back to main`n2. Push and create a PR`n3. Keep the branch`n4. Discard" -UserMessage "finish the branch"`
3. MB5 over VS Code: the palette's first four buttons should be the four options; clicking one types the full option line + Enter. If AI suggestions are enabled, none of them should parrot a menu option (the dedup filter sees the options as rule replies).
