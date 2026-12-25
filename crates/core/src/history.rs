//! The SQLite database: unfinished jobs and past downloads.

use crate::{DownloadJob, HistoryEntry, JobId, JobRequest, JobStatus, Result};
use std::path::Path;

pub struct Store {
    _db: rusqlite::Connection,
}

impl Store {
    pub fn open(_path: &Path) -> Result<Self> {
        todo!()
    }

    /// Saves a new job as waiting and returns its ID. IDs are never reused.
    pub fn add(&mut self, _request: &JobRequest) -> Result<JobId> {
        todo!()
    }

    pub fn set_status(&mut self, _id: JobId, _status: &JobStatus) -> Result<()> {
        todo!()
    }

    pub fn set_media(&mut self, _id: JobId, _request: &JobRequest) -> Result<()> {
        todo!()
    }

    /// Jobs to show again after a restart. Interrupted ones come back as `Paused`.
    pub fn unfinished(&self) -> Result<Vec<DownloadJob>> {
        todo!()
    }

    /// Finished downloads, newest first. `%` and `_` in the search are ordinary characters.
    pub fn history(&self, _search: &str) -> Result<Vec<HistoryEntry>> {
        todo!()
    }

    pub fn remove(&mut self, _id: JobId) -> Result<()> {
        todo!()
    }
}
