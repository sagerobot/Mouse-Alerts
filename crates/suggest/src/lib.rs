//! LLM reply-suggestion client: prompt building, OpenAI-compatible HTTP, tolerant parsing.
//! Pure functions (prompt/parse) are unit-tested; the HTTP client is tested against wiremock.

mod parse;
pub use parse::parse_suggestions;
