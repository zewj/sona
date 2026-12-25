//! Runs a program so that stopping it also stops everything it started.

use crate::Result;
use std::ffi::OsString;
use std::path::Path;
use tokio::sync::watch;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Run,
    Pause,
    Cancel,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Exit {
    Success,
    /// Everything written to stderr.
    Failed(String),
    /// `control` changed to this, and the whole process tree is gone.
    Stopped(Control),
}

/// Calls `on_line` for each stdout line. Opens no console window. Dropping the future also ends the process tree.
pub async fn run(
    _program: &Path,
    _args: &[OsString],
    _control: &mut watch::Receiver<Control>,
    _on_line: &mut (dyn FnMut(&str) + Send),
) -> Result<Exit> {
    todo!()
}
