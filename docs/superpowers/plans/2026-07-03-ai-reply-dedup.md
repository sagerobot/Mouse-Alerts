# Guaranteed AI-vs-Rule Reply Dedup Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Guarantee AI-suggested palette replies are never the same or practically the same as the rule-based canned replies, via a code-level filter in `crates/suggest`, plus a tightened prompt hint.

**Architecture:** A pure normalize + token-containment near-duplicate check in `crates/suggest/src/parse.rs`, threaded as an `exclude: &[String]` parameter through `parse_suggestions`/`parse_generation` into `clean_replies` so exclusion runs BEFORE the cap-at-4 (dropped dupes free slots). `generate()` passes the `rule_replies` it already receives. The dedup hint in `build_user_prompt` gets stronger wording.

**Tech Stack:** Rust (cargo workspace), plain `cargo test`. No new dependencies.

**Spec:** `docs/superpowers/specs/2026-07-03-ai-reply-dedup-design.md`

## Global Constraints

- Filter semantics (verbatim from spec): normalize = lowercase, strip every char that is not a letter, digit, or whitespace, collapse whitespace. Drop an AI reply when, for any rule reply: the normalized strings are equal, OR either side's token sequence appears as a contiguous subsequence of the other's AND the shorter side has >= 2 tokens.
- Containment is token-based, never raw substring.
- Self-dedup among AI replies upgrades to normalized equality only — containment applies only against rule replies.
- Unconditional: no config, no toggle.
- Presenter, palette, TurnStore untouched. The only file outside `crates/suggest` that changes is `app/src-tauri/src/benchmark.rs` (call-site signature update, passes `&[]`).
- Empty exclude list must be a behavioral no-op (except the self-dedup upgrade from case-insensitive to normalized).
- Work happens on the existing branch `feat/summary-voice-prompt`.

---

### Task 1: Near-duplicate filter threaded into reply parsing

**Files:**
- Modify: `crates/suggest/src/parse.rs` (signatures at lines 44, 55; `clean_replies` at line 29; new helper fns; tests)
- Modify: `crates/suggest/src/client.rs:106` (pass `rule_replies`)
- Modify: `app/src-tauri/src/benchmark.rs:127` (pass `&[]`)
- Test: `crates/suggest/src/parse.rs` (`mod tests`)

**Interfaces:**
- Consumes: existing `clean_line`, `strip_think`, `first_json_array`, `first_json_object` in `parse.rs` (unchanged).
- Produces: `pub fn parse_suggestions(raw: &str, exclude: &[String]) -> Vec<String>` and `pub fn parse_generation(raw: &str, exclude: &[String]) -> Generation` — the new public signatures every caller uses. Also private `fn normalize(s: &str) -> String` and `fn is_near_duplicate(a: &str, b: &str) -> bool` (Task 2 does not use them; nothing else does either).

- [ ] **Step 1: Write the failing tests**

Add to `mod tests` in `crates/suggest/src/parse.rs`, after `parse_generation_garbage_yields_empty`:

```rust
    #[test]
    fn excludes_normalized_variants_of_rule_replies() {
        let rules = vec!["commit it".to_string(), "ok".to_string()];
        // Case/punctuation variant of a rule reply is dropped.
        assert_eq!(parse_suggestions(r#"["Commit it!", "show me the diff"]"#, &rules), vec!["show me the diff"]);
        // A 1-token rule still kills its exact (normalized) match.
        assert!(parse_suggestions(r#"["OK"]"#, &rules).is_empty());
    }

    #[test]
    fn excludes_token_containment_in_both_directions() {
        // Rule contained in the AI reply (filler around a rule reply).
        let rules = vec!["commit it".to_string()];
        assert!(parse_suggestions(r#"["Yes, commit it", "commit it and push"]"#, &rules).is_empty());
        // AI reply contained in the rule (shorter side is the 2-token AI reply).
        let long_rule = vec!["sounds good to me".to_string()];
        assert!(parse_suggestions(r#"["sounds good"]"#, &long_rule).is_empty());
    }

    #[test]
    fn one_token_side_never_matches_by_containment() {
        let rules = vec!["ok".to_string(), "commit it".to_string()];
        // A 1-token rule does not kill a longer reply that contains it.
        assert_eq!(parse_suggestions(r#"["look ok to you?"]"#, &rules), vec!["look ok to you?"]);
        // A 1-token AI reply survives a longer rule that contains it.
        assert_eq!(parse_suggestions(r#"["commit"]"#, &rules), vec!["commit"]);
    }

    #[test]
    fn containment_is_token_based_not_substring() {
        let rules = vec!["run it".to_string()];
        // "outrun it" contains the substring "run it" but not the token sequence [run, it].
        assert_eq!(parse_suggestions(r#"["outrun it"]"#, &rules), vec!["outrun it"]);
    }

    #[test]
    fn excluded_dupes_free_slots_before_the_cap() {
        // 5 candidates, one a rule dupe: all 4 non-dupes survive (filter runs pre-cap).
        let rules = vec!["sounds good".to_string()];
        assert_eq!(
            parse_suggestions(r#"["sounds good", "a", "b", "c", "d"]"#, &rules),
            vec!["a", "b", "c", "d"]
        );
    }

    #[test]
    fn self_dedup_is_normalized_not_just_case_insensitive() {
        // Punctuation variants from the model itself collapse too (first one wins).
        assert_eq!(parse_suggestions(r#"["Commit it!", "commit it"]"#, &[]), vec!["Commit it!"]);
    }

    #[test]
    fn parse_generation_excludes_rule_dupes_too() {
        let rules = vec!["commit it".to_string()];
        let raw = r#"{"summary": "Commit? All tests pass.", "replies": ["yes, commit it", "show me the diff"]}"#;
        let g = parse_generation(raw, &rules);
        assert_eq!(g.summary.as_deref(), Some("Commit? All tests pass."));
        assert_eq!(g.replies, vec!["show me the diff"]);
    }
```

These call the NEW two-argument signatures, so the crate will not compile until Step 3 — that compile failure is the RED state. Do NOT update the existing one-argument test calls yet; they fail to compile together with these, which is expected.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p suggest`
Expected: COMPILE ERROR — `parse_suggestions`/`parse_generation` take 1 argument but 2 were supplied (the new tests) — plus, after Step 3's signature change, the old call sites. Either direction of arity mismatch counts as RED here.

- [ ] **Step 3: Implement the filter and thread the parameter**

In `crates/suggest/src/parse.rs`:

3a. After `clean_line` (below line 25), add the two helpers:

```rust
/// Normalize for near-duplicate comparison: lowercase, strip everything but
/// letters/digits/whitespace, collapse whitespace. Unicode letters survive.
fn normalize(s: &str) -> String {
    let kept: String = s.to_lowercase().chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "Practically the same": normalized-equal, or one side's token sequence appears
/// contiguously inside the other's — with the guard that the shorter side must have
/// >= 2 tokens, so a 1-token reply can only match exactly. Token-based, never raw
/// substring, so "run it" can't match inside "outrun it".
fn is_near_duplicate(a: &str, b: &str) -> bool {
    let (na, nb) = (normalize(a), normalize(b));
    if na == nb { return true; }
    let ta: Vec<&str> = na.split_whitespace().collect();
    let tb: Vec<&str> = nb.split_whitespace().collect();
    let (short, long) = if ta.len() <= tb.len() { (&ta, &tb) } else { (&tb, &ta) };
    short.len() >= 2 && long.windows(short.len()).any(|w| w == short.as_slice())
}
```

3b. Replace `clean_replies` (currently lines 27-39) with:

```rust
/// Reply hygiene over a parsed JSON array: strings only, cleaned, deduped against each
/// other (normalized equality) and against `exclude` (the rule-based replies already on
/// screen; near-duplicate check), capped at MAX_REPLIES. Exclusion runs BEFORE the cap,
/// so a dropped dupe frees its slot for the next candidate.
fn clean_replies(values: &[serde_json::Value], exclude: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in values {
        let Some(s) = v.as_str() else { continue };
        let Some(s) = clean_line(s.trim(), MAX_REPLY_CHARS) else { continue };
        if out.iter().any(|e| normalize(e) == normalize(&s)) { continue; }
        if exclude.iter().any(|r| is_near_duplicate(&s, r)) { continue; }
        out.push(s);
        if out.len() == MAX_REPLIES { break; }
    }
    out
}
```

3c. Update `parse_suggestions` (currently lines 41-48) — signature, doc comment, and the `clean_replies` call:

```rust
/// Extract up to 4 clean reply strings from raw model output: strip `<think>` blocks, find the
/// first parseable JSON array anywhere in the text (fences/prose are skipped naturally), then
/// keep trimmed non-empty strings, truncated to 80 chars, deduped (normalized) against each
/// other and against `exclude` (the canned replies already on screen).
pub fn parse_suggestions(raw: &str, exclude: &[String]) -> Vec<String> {
    let cleaned = strip_think(raw);
    let Some(values) = first_json_array(&cleaned) else { return Vec::new() };
    clean_replies(&values, exclude)
}
```

3d. Update `parse_generation` (currently lines 50-66) — signature and both branches:

```rust
/// Parse a generation-call response under the OBJECT contract
/// `{"summary": "...", "replies": [...]}`, falling back to the legacy bare-array scan
/// (replies only, no summary) when the model ignored the object shape. Both branches are
/// `strip_think`-cleaned; the summary gets the same one-line hygiene as replies, capped
/// at 100 chars. Replies near-duplicating an `exclude` entry are dropped.
pub fn parse_generation(raw: &str, exclude: &[String]) -> Generation {
    let cleaned = strip_think(raw);
    if let Some(obj) = first_json_object(&cleaned) {
        if let Some(arr) = obj["replies"].as_array() {
            return Generation {
                summary: obj["summary"].as_str().and_then(|s| clean_line(s.trim(), MAX_SUMMARY_CHARS)),
                replies: clean_replies(arr, exclude),
            };
        }
    }
    Generation { summary: None, replies: parse_suggestions(raw, exclude) }
}
```

3e. Update the two external call sites:

`crates/suggest/src/client.rs:106`:
```rust
    let out = crate::parse_generation(&raw, rule_replies);
```

`app/src-tauri/src/benchmark.rs:127` (the benchmark sends no rule replies — `build_user_prompt(msgs, &[])` on the line above — so it excludes nothing):
```rust
    Ok((started.elapsed().as_millis(), suggest::parse_suggestions(&raw, &[])))
```

3f. Mechanically add the `, &[]` argument to every EXISTING one-argument test call in `parse.rs`'s `mod tests` (do not change their assertions). The full list — `parses_a_bare_json_array`, `parses_array_inside_markdown_fences_and_prose`, `strips_think_blocks_before_scanning`, `unclosed_think_block_drops_the_tail`, `skips_non_string_elements_and_empties`, `dedupes_case_insensitively_and_caps_at_four`, `truncates_each_reply_to_80_chars`, `brackets_inside_strings_do_not_confuse_the_scanner`, `garbage_returns_empty` (3 calls), `control_chars_are_flattened_to_single_line` (3 calls) — all become `parse_suggestions(..., &[])`; and `parse_generation_reads_object_with_summary_and_replies`, `parse_generation_tolerates_fences_prose_and_think_blocks`, `parse_generation_falls_back_to_bare_array_with_no_summary`, `parse_generation_object_without_replies_key_falls_back_to_array_scan`, `parse_generation_flattens_and_caps_the_summary_at_100_chars`, `parse_generation_blank_or_missing_summary_is_none` (3 calls), `parse_generation_object_replies_get_reply_hygiene`, `parse_generation_garbage_yields_empty` — all become `parse_generation(..., &[])`.

- [ ] **Step 4: Run the suggest tests to verify they pass**

Run: `cargo test -p suggest`
Expected: PASS — all pre-existing tests (now with `&[]`) plus the 7 new ones.

- [ ] **Step 5: Build the workspace to verify the benchmark call site**

Run: `cargo check --workspace`
Expected: clean (no errors; `benchmark.rs` compiles against the new signature).

- [ ] **Step 6: Commit**

```bash
git add crates/suggest/src/parse.rs crates/suggest/src/client.rs app/src-tauri/src/benchmark.rs
git commit -m "feat(suggest): drop AI replies that near-duplicate the rule-based canned replies

Co-Authored-By: Claude Fable 5 <noreply@anthropic.com>"
```

---

### Task 2: Tightened dedup hint in build_user_prompt

**Files:**
- Modify: `crates/suggest/src/prompt.rs:58-62` (the dedup line in `build_user_prompt`) and the `user_prompt_omits_dedup_section_when_no_rule_replies` test
- Test: `crates/suggest/src/prompt.rs` (`mod tests`)

**Interfaces:**
- Consumes: `pub fn build_user_prompt(exchanges: &[RecentMessage], rule_replies: &[String]) -> String` (existing; signature unchanged).
- Produces: nothing new — only the hint copy inside the returned string changes.

- [ ] **Step 1: Write the failing test and update the omission test's marker**

In `mod tests` in `crates/suggest/src/prompt.rs`, add after `user_prompt_omits_dedup_section_when_no_rule_replies`:

```rust
    #[test]
    fn user_prompt_dedup_hint_forbids_trivial_variants() {
        let p = build_user_prompt(&[msg("assistant", "Done.")], &["sounds good".into()]);
        assert!(p.contains("canned replies on screen"));
        assert!(p.contains("trivial variants"));
        assert!(p.contains("sounds good"));
    }
```

And update the existing omission test — its old marker string ("Do not duplicate") will no longer exist anywhere, which would make it pass vacuously even if the hint leaked. Replace its body:

```rust
    #[test]
    fn user_prompt_omits_dedup_section_when_no_rule_replies() {
        let p = build_user_prompt(&[msg("assistant", "hi")], &[]);
        assert!(!p.contains("canned replies on screen"));
    }
```

- [ ] **Step 2: Run the tests to verify the new one fails**

Run: `cargo test -p suggest user_prompt_dedup_hint_forbids_trivial_variants`
Expected: FAIL — the current hint text contains neither "canned replies on screen" as phrased below... note the CURRENT text is "The user already has these canned replies on screen. Do not duplicate them:" which DOES contain "canned replies on screen", but does NOT contain "trivial variants" — the `p.contains("trivial variants")` assertion is the failing one.

- [ ] **Step 3: Replace the hint wording**

In `build_user_prompt` (`crates/suggest/src/prompt.rs`), replace:

```rust
    if !rule_replies.is_empty() {
        p.push_str(&format!(
            "The user already has these canned replies on screen. Do not duplicate them: {}\n\n",
            serde_json::to_string(rule_replies).unwrap_or_default()
        ));
    }
```

with:

```rust
    if !rule_replies.is_empty() {
        p.push_str(&format!(
            "The user already has these canned replies on screen: {}\nDo NOT suggest any of them or trivial variants of them (rewording, added filler, punctuation or case changes) - each of your replies must offer something these do not.\n\n",
            serde_json::to_string(rule_replies).unwrap_or_default()
        ));
    }
```

- [ ] **Step 4: Run the suggest tests to verify everything passes**

Run: `cargo test -p suggest`
Expected: PASS — including `user_prompt_contains_transcript_roles_and_texts` (still finds "sounds good" in the hint) and the updated omission test.

- [ ] **Step 5: Commit**

```bash
git add crates/suggest/src/prompt.rs
git commit -m "feat(suggest): tighten the dedup hint - forbid trivial variants of canned replies

Co-Authored-By: Claude Fable 5 <noreply@anthropic.com>"
```

---

## Manual verification (after implementation)

Not part of the tasks' pass/fail gates (needs the live daemon + a local model):

1. Rebuild + relaunch the daemon per CLAUDE.md (`Get-Process app | Stop-Process -Force`; `cd app && npx tauri build --no-bundle`; `Start-Process "target\release\app.exe"`).
2. `powershell -File scripts/trigger-alert.ps1 -Kind notification -LastMessage "All tests pass. Want me to commit?" -UserMessage "add the search shortcut"`, then MB5 over VS Code: no AI suggestion should echo (or trivially reword) a visible canned reply.
