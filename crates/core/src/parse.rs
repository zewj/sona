//! Reads what yt-dlp prints.

use crate::{Error, MediaMetadata, Progress, Result};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    /// `@j {json}`
    Metadata(MediaMetadata),
    /// `@p {json}`
    Progress(Progress),
    /// `@p` with status "finished": conversion comes next.
    Downloaded,
    /// `@f "json string"`: the finished file.
    File(PathBuf),
}

/// Anything unrecognised is `None`, never an error.
pub fn line(_line: &str) -> Option<Line> {
    todo!()
}

/// Reads `-J --flat-playlist` output: one item, or a playlist's or search's entries.
pub fn resolved(_json: &str) -> Result<Vec<MediaMetadata>> {
    todo!()
}

/// Turns yt-dlp's stderr into an error the user can act on.
pub fn error(_stderr: &str) -> Error {
    todo!()
}
