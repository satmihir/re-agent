pub mod agents;
pub mod anthropic;
pub mod auth;
pub(crate) mod auto;
pub(crate) mod cache;
pub(crate) mod cancellation;
pub mod catalog;
pub mod chat;
pub mod checkpoint;
pub mod cli;
pub mod compact;
pub mod context;
pub mod context_gc;
pub(crate) mod credential_command;
pub mod errors;
mod file_diff;
pub(crate) mod friction;
pub(crate) mod friction_export;
/// Stateless Gemini Interactions requests and native response replay.
pub mod gemini;
/// Trusted image observations carried through context projections.
pub(crate) mod image_context;
/// Independent API-key-backed image generation requests.
pub(crate) mod image_generation;
/// Bounded image previews and immutable content-addressed storage.
pub(crate) mod images;
pub mod jev;
/// Session-owned background executions and their bounded observations.
pub(crate) mod jobs;
mod mcp;
pub mod openai;
mod outcome_view;
pub(crate) mod process;
pub mod provider;
pub mod raw;
pub mod render;
pub(crate) mod routing_packet;
pub mod run_loop;
pub mod runtime;
pub mod schemas;
/// Trusted-local ownership and concurrent control of root Sessions.
pub mod session_api;
/// JSON lines over a Unix socket, so another process can use a served Session's API.
pub mod session_socket;
pub(crate) mod skills;
mod suggest_reply;
pub mod terminal;
pub mod tool_exec;
pub mod tool_files;
pub mod tool_git;
/// Explicit image viewing and artifact generation tools.
pub(crate) mod tool_images;
pub mod tools;
pub mod trace;
pub mod transport;
pub mod types;
mod user_shell;
pub mod workspace;
