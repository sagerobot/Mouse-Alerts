//! LLM reply-suggestion client: prompt building, OpenAI-compatible HTTP, tolerant parsing.
//! Pure functions (prompt/parse) are unit-tested; the HTTP client is tested against wiremock.

mod client;
mod enhance;
mod parse;
mod prompt;
pub use client::*;
pub use enhance::*;
pub use parse::{parse_suggestions, parse_generation, parse_judge, Generation};
pub use prompt::*;
