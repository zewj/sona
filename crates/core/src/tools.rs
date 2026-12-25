//! Installs and updates Sona's own yt-dlp and ffmpeg.

use crate::config::Paths;
use crate::{Config, Result, ToolStatus};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub struct ToolPaths {
    pub ytdlp: PathBuf,
    /// The ffmpeg program or its folder. `None` when it is on PATH.
    pub ffmpeg: Option<PathBuf>,
}

/// Installs what is missing and updates what is old, reporting as it goes and ending with `Ready`.
/// A failed update is a warning when an installed copy still works.
pub async fn prepare(
    _paths: &Paths,
    _config: &Config,
    _report: &(dyn Fn(ToolStatus) + Send + Sync),
) -> Result<ToolPaths> {
    todo!()
}
