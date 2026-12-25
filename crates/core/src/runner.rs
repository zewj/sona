//! Takes one job from link to saved file.

use crate::process::Control;
use crate::tools::ToolPaths;
use crate::{Config, JobRequest, JobStatus, MediaMetadata};
use std::path::Path;
use tokio::sync::watch;

pub enum Update {
    Status(JobStatus),
    Metadata(MediaMetadata),
}

/// Runs until `Done`, `Failed`, `Paused` or `Cancelled`, which is returned rather than sent to `update`.
/// Pausing keeps `work` so yt-dlp can continue from it. Every other ending deletes it.
pub async fn run(
    _request: &JobRequest,
    _tools: &ToolPaths,
    _config: &Config,
    _work: &Path,
    _control: watch::Receiver<Control>,
    _update: &(dyn Fn(Update) + Send + Sync),
) -> JobStatus {
    todo!()
}
