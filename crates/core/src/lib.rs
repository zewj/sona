//! Sona's download engine. It knows nothing about the window that drives it.

pub mod args;
pub mod config;
mod covers;
pub mod engine;
pub mod error;
pub mod history;
pub mod ingest;
pub mod model;
pub mod naming;
pub mod parse;
pub mod process;
pub mod runner;
pub mod saving;
pub mod spotify;
pub mod tools;

pub use config::Config;
pub use engine::Engine;
pub use error::{Error, Result};
pub use model::*;
