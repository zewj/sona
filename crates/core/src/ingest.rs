//! Decides whether typed text is links or a search, and when to retry.

use crate::{Error, Result, SearchSite};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub enum Ingest {
    Links(Vec<String>),
    /// The yt-dlp target, such as `ytsearch5:words`.
    Search { query: String, target: String },
}

pub fn read(_text: &str, _site: SearchSite) -> Result<Ingest> {
    todo!()
}

/// How long to wait before attempt `attempt` (the first retry is 1), or `None` to give up.
pub fn retry_delay(_error: &Error, _attempt: u32) -> Option<Duration> {
    todo!()
}
