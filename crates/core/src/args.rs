//! Builds yt-dlp command lines.

use crate::tools::ToolPaths;
use crate::{Config, JobRequest};
use std::ffi::OsString;
use std::path::Path;

/// Downloads one item into `work`, printing the lines `parse::line` reads.
pub fn download(_request: &JobRequest, _tools: &ToolPaths, _config: &Config, _work: &Path) -> Vec<OsString> {
    todo!()
}

/// Looks up a link or an `ytsearch5:`-style query without downloading, as one JSON document.
pub fn resolve(_target: &str, _tools: &ToolPaths, _config: &Config) -> Vec<OsString> {
    todo!()
}
