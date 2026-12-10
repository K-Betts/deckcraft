//! Ask AI: the maths edition's chat panel talks to a model through this crate.
//!
//! - [`provider`]: LM Studio and Ollama on this computer (OpenAI-compatible chat completions, local
//!   addresses only), Gemini (`generateContent` with function calling) and Claude (the Messages API
//!   with tool use). Nothing here runs until the teacher sends a message.
//! - [`tools`]: the model's tools are a subset of the MCP server's (`deckcraft_mcp::tool_definitions`
//!   and `deckcraft_mcp::call_tool`), so Ask AI and AI apps can't drift apart. Each tool call becomes
//!   control-channel calls the window runs on its own thread ([`agent::Event::Control`]).
//! - [`agent`]: one request at a time on a worker thread; the window polls its events.
//! - [`keys`]: API keys in the system keychain, never in settings files or logs.
//! - [`privacy`]: a cheap check for decks that look like they hold pupil data.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

pub mod agent;
mod anthropic;
pub mod chat;
mod gemini;
pub mod http;
pub mod keys;
mod openai;
pub mod privacy;
pub mod provider;
pub mod tools;

#[cfg(test)]
mod tests;
