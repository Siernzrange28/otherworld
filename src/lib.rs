//! Otherworld: calm, living second-screen monitor for AI coding agents.

mod agent;
mod cli;
mod config;
mod display;
mod hooks;
mod http;
mod json;
mod link;
mod metrics;
mod model;
mod open;
mod prove;
mod server;
mod service;
mod setup;
mod sources;

pub use cli::run;
