//! Turns metadata into a safe relative path.

use crate::{MediaMetadata, Result};
use std::path::PathBuf;

/// Fills `{artist}`, `{album}`, `{track}`, `{title}`, `{id}`, `{site}` and `{ext}`.
pub fn render(_template: &str, _media: &MediaMetadata, _extension: &str) -> PathBuf {
    todo!()
}

/// Rejects unknown fields, unbalanced braces, and templates without `{title}` or `{id}`, or not ending in `.{ext}`.
pub fn check(_template: &str) -> Result<()> {
    todo!()
}

/// Makes one file or folder name safe on Windows, macOS and Linux.
pub fn sanitize(_name: &str) -> String {
    todo!()
}
