//! Moves a finished file into the user's folder.

use crate::Result;
use std::path::{Path, PathBuf};

/// Moves `file` to `folder/relative`, adding " (2)" and so on rather than replacing anything.
pub fn save(_file: &Path, _folder: &Path, _relative: &Path) -> Result<PathBuf> {
    todo!()
}
