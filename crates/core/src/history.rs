//! The SQLite database: unfinished jobs and past downloads.

use crate::{DownloadJob, Error, HistoryEntry, JobId, JobRequest, JobStatus, Result};
use rusqlite::{Connection, ErrorCode, OptionalExtension, Row, TransactionBehavior, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SCHEMA_VERSION: i64 = 1;
const HISTORY_LIMIT: i64 = 500;

pub struct Store {
    db: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| Error::file(folder, e))?;
        }
        Self::connect(path).map_err(|e| match e.sqlite_error_code() {
            Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) => Error::Database(format!(
                "{} is damaged. Move it to another folder, then start Sona again.",
                path.display()
            )),
            Some(ErrorCode::CannotOpen | ErrorCode::ReadOnly | ErrorCode::PermissionDenied) => {
                Error::file(path, e)
            }
            _ => database(e),
        })?
    }

    /// The outer error is SQLite's, so `open` can name the file in its message.
    fn connect(path: &Path) -> rusqlite::Result<Result<Self>> {
        let mut db = Connection::open(path)?;
        db.busy_timeout(Duration::from_secs(5))?;
        // Before anything that writes, so a newer file is left as it is.
        if schema_version(&db)? > SCHEMA_VERSION {
            return Ok(Err(Error::Database(
                "a newer version of Sona saved them. Update Sona, then open it again.".into(),
            )));
        }
        db.pragma_update(None, "journal_mode", "WAL")?;

        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS jobs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                url TEXT NOT NULL,
                title TEXT,
                artist TEXT,
                album TEXT,
                media TEXT NOT NULL,
                format TEXT NOT NULL,
                quality TEXT NOT NULL,
                status TEXT NOT NULL,
                path TEXT,
                error TEXT,
                finished_at INTEGER
            );",
        )?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        // Kept while running so they can be retried, but nothing shows them after a restart.
        tx.execute("DELETE FROM jobs WHERE status = 'cancelled'", [])?;
        tx.commit()?;
        Ok(Ok(Self { db }))
    }

    /// Saves a new job as waiting and returns its ID. IDs are never reused.
    pub fn add(&mut self, request: &JobRequest) -> Result<JobId> {
        let media = &request.media;
        self.db
            .execute(
                "INSERT INTO jobs (url, title, artist, album, media, format, quality, status)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'waiting')",
                params![
                    media.url,
                    media.title,
                    media.artist,
                    media.album,
                    json(media)?,
                    name(&request.format)?,
                    name(&request.quality)?,
                ],
            )
            .map_err(database)?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn set_status(&mut self, id: JobId, status: &JobStatus) -> Result<()> {
        let (name, path, error, finished_at) = match status {
            JobStatus::Waiting => ("waiting", None, None, None),
            JobStatus::Downloading(_) => ("downloading", None, None, None),
            JobStatus::Converting => ("converting", None, None, None),
            JobStatus::Retrying { .. } => ("retrying", None, None, None),
            JobStatus::Paused => ("paused", None, None, None),
            JobStatus::Done(path) => ("done", Some(path.to_string_lossy()), None, Some(now())),
            JobStatus::Failed(message) => ("failed", None, Some(message), None),
            JobStatus::Cancelled => ("cancelled", None, None, None),
        };
        // Progress arrives many times a second and none of it is stored.
        if !status.is_finished() {
            let stored: Option<String> = self
                .db
                .prepare_cached("SELECT status FROM jobs WHERE id = ?1")
                .and_then(|mut query| query.query_row([id], |row| row.get(0)).optional())
                .map_err(database)?;
            if stored.is_none_or(|stored| stored == name) {
                return Ok(());
            }
        }
        self.db
            .execute(
                "UPDATE jobs SET status = ?2, path = ?3, error = ?4, finished_at = ?5 WHERE id = ?1",
                params![id, name, path, error, finished_at],
            )
            .map_err(database)?;
        Ok(())
    }

    pub fn set_media(&mut self, id: JobId, request: &JobRequest) -> Result<()> {
        let media = &request.media;
        self.db
            .execute(
                "UPDATE jobs SET url = ?2, title = ?3, artist = ?4, album = ?5, media = ?6,
                 format = ?7, quality = ?8 WHERE id = ?1",
                params![
                    id,
                    media.url,
                    media.title,
                    media.artist,
                    media.album,
                    json(media)?,
                    name(&request.format)?,
                    name(&request.quality)?,
                ],
            )
            .map_err(database)?;
        Ok(())
    }

    /// Jobs to show again after a restart. Interrupted ones come back as `Paused`.
    pub fn unfinished(&self) -> Result<Vec<DownloadJob>> {
        let mut query = self
            .db
            .prepare(
                "SELECT id, media, format, quality, status, error FROM jobs
                 WHERE status NOT IN ('done', 'cancelled') ORDER BY id",
            )
            .map_err(database)?;
        let jobs = query
            .query_map([], |row| {
                let status = match row.get_ref("status")?.as_str()? {
                    "failed" => JobStatus::Failed(row.get("error")?),
                    _ => JobStatus::Paused,
                };
                Ok(DownloadJob {
                    id: row.get("id")?,
                    request: request(row)?,
                    status,
                })
            })
            .map_err(database)?;
        jobs.collect::<rusqlite::Result<_>>().map_err(database)
    }

    /// Finished downloads, newest first. `%` and `_` in the search are ordinary characters.
    pub fn history(&self, search: &str) -> Result<Vec<HistoryEntry>> {
        // instr has no wildcards, and SQLite's lower only changes ASCII letters.
        let mut query = self
            .db
            .prepare(
                "SELECT id, media, format, quality, path, finished_at FROM jobs
                 WHERE status = 'done' AND (
                    instr(lower(coalesce(title, '')), lower(?1))
                    OR instr(lower(coalesce(artist, '')), lower(?1))
                    OR instr(lower(coalesce(album, '')), lower(?1)))
                 ORDER BY finished_at DESC, id DESC LIMIT ?2",
            )
            .map_err(database)?;
        let entries = query
            .query_map(params![search, HISTORY_LIMIT], |row| {
                let path = PathBuf::from(row.get::<_, String>("path")?);
                Ok(HistoryEntry {
                    id: row.get("id")?,
                    request: request(row)?,
                    missing: !path.exists(),
                    path,
                    finished_at: row.get("finished_at")?,
                })
            })
            .map_err(database)?;
        entries.collect::<rusqlite::Result<_>>().map_err(database)
    }

    pub fn remove(&mut self, id: JobId) -> Result<()> {
        self.db
            .execute("DELETE FROM jobs WHERE id = ?1", [id])
            .map_err(database)?;
        Ok(())
    }
}

fn schema_version(db: &Connection) -> rusqlite::Result<i64> {
    db.pragma_query_value(None, "user_version", |row| row.get(0))
}

fn request(row: &Row) -> rusqlite::Result<JobRequest> {
    Ok(JobRequest {
        media: parse(row, "media", |text| serde_json::from_str(text))?,
        format: parse(row, "format", from_name)?,
        quality: parse(row, "quality", from_name)?,
    })
}

fn parse<T>(
    row: &Row,
    column: &str,
    read: impl Fn(&str) -> serde_json::Result<T>,
) -> rusqlite::Result<T> {
    let index = row.as_ref().column_index(column)?;
    read(row.get_ref(index)?.as_str()?).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn json(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|e| Error::Database(e.to_string()))
}

/// The serde name of a plain enum, without the quotes JSON puts around it.
fn name(value: &impl Serialize) -> Result<String> {
    Ok(json(value)?.trim_matches('"').to_owned())
}

fn from_name<T: DeserializeOwned>(name: &str) -> serde_json::Result<T> {
    serde_json::from_value(name.into())
}

fn database(error: rusqlite::Error) -> Error {
    Error::Database(match error.sqlite_error_code() {
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => {
            "another program is using them. Close it, then try again.".into()
        }
        Some(ErrorCode::DiskFull) => "the disk is full. Free up some space, then try again.".into(),
        _ => error.to_string(),
    })
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FormatPreset, MediaMetadata, Progress, Quality};
    use std::sync::atomic::{AtomicU32, Ordering};

    struct TempFolder(PathBuf);

    impl TempFolder {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let name = format!(
                "sona-history-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            Self(std::env::temp_dir().join(name))
        }

        fn file(&self) -> PathBuf {
            self.0.join("sona.db")
        }

        fn open(&self) -> Store {
            Store::open(&self.file()).unwrap()
        }
    }

    impl Drop for TempFolder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn song(title: &str) -> JobRequest {
        JobRequest {
            media: MediaMetadata {
                id: "abc".into(),
                url: "https://example.com/abc".into(),
                title: Some(title.into()),
                artist: Some("Björk".into()),
                album: Some("Homogenic".into()),
                track: Some(3),
                seconds: Some(61.5),
                thumbnail: None,
                site: "Example".into(),
                playlist: Some("Best of".into()),
            },
            format: FormatPreset::Flac,
            quality: Quality::Kbps320,
        }
    }

    fn finish(store: &mut Store, request: &JobRequest) -> JobId {
        let id = store.add(request).unwrap();
        store
            .set_status(id, &JobStatus::Done("song.flac".into()))
            .unwrap();
        id
    }

    fn titles(store: &Store, search: &str) -> Vec<String> {
        store
            .history(search)
            .unwrap()
            .into_iter()
            .filter_map(|e| e.request.media.title)
            .collect()
    }

    #[test]
    fn statuses_after_reopening() {
        let temp = TempFolder::new();
        let failed = JobStatus::Failed("No such video".into());
        let cases = [
            (JobStatus::Waiting, Some(JobStatus::Paused)),
            (
                JobStatus::Downloading(Progress::default()),
                Some(JobStatus::Paused),
            ),
            (JobStatus::Converting, Some(JobStatus::Paused)),
            (
                JobStatus::Retrying {
                    attempt: 1,
                    in_seconds: 5,
                },
                Some(JobStatus::Paused),
            ),
            (JobStatus::Paused, Some(JobStatus::Paused)),
            (failed.clone(), Some(failed)),
            (JobStatus::Cancelled, None),
            (JobStatus::Done("a.flac".into()), None),
        ];
        let mut expected = Vec::new();
        let mut store = temp.open();
        for (status, after) in cases {
            let id = store.add(&song("Jóga")).unwrap();
            store.set_status(id, &status).unwrap();
            if let Some(status) = after {
                expected.push(DownloadJob {
                    id,
                    request: song("Jóga"),
                    status,
                });
            }
        }
        assert_eq!(store.unfinished().unwrap(), expected);
        drop(store);
        assert_eq!(temp.open().unfinished().unwrap(), expected);
    }

    #[test]
    fn finished_download_keeps_its_path_and_time() {
        let temp = TempFolder::new();
        let path = PathBuf::from("音楽/Sigur Rós/Ágætis byrjun 🎵.flac");
        let before = now();
        let mut store = temp.open();
        let id = store.add(&song("Jóga")).unwrap();
        store
            .set_status(id, &JobStatus::Done(path.clone()))
            .unwrap();
        drop(store);

        let entries = temp.open().history("").unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!((entries[0].id, &entries[0].path), (id, &path));
        assert_eq!(entries[0].request, song("Jóga"));
        assert!((before..=now()).contains(&entries[0].finished_at));
    }

    #[test]
    fn every_format_and_quality_round_trips() {
        let temp = TempFolder::new();
        let mut store = temp.open();
        let mut expected = Vec::new();
        for format in FormatPreset::ALL {
            for quality in Quality::ALL {
                let request = JobRequest {
                    format,
                    quality,
                    ..song("a")
                };
                store.add(&request).unwrap();
                expected.push(request);
            }
        }
        let saved: Vec<_> = store
            .unfinished()
            .unwrap()
            .into_iter()
            .map(|j| j.request)
            .collect();
        assert_eq!(saved, expected);
    }

    #[test]
    fn retrying_a_failed_job_clears_its_error() {
        let temp = TempFolder::new();
        let mut store = temp.open();
        let id = store.add(&song("a")).unwrap();
        store
            .set_status(id, &JobStatus::Failed("No".into()))
            .unwrap();
        store.set_status(id, &JobStatus::Waiting).unwrap();
        let error: Option<String> = store
            .db
            .query_row("SELECT error FROM jobs", [], |row| row.get(0))
            .unwrap();
        assert_eq!(error, None);
        assert_eq!(store.unfinished().unwrap()[0].status, JobStatus::Paused);
    }

    #[test]
    fn search_ignores_ascii_case_and_has_no_wildcards() {
        let temp = TempFolder::new();
        let mut store = temp.open();
        for title in ["100% Pure", "snake_case", r"back\slash", "It's plain"] {
            finish(&mut store, &song(title));
        }
        assert_eq!(titles(&store, "%"), ["100% Pure"]);
        assert_eq!(titles(&store, "_"), ["snake_case"]);
        assert_eq!(titles(&store, r"\"), [r"back\slash"]);
        assert_eq!(titles(&store, "IT'S PL"), ["It's plain"]);
        assert_eq!(titles(&store, "homoGENIC").len(), 4);
        assert_eq!(titles(&store, "BJö").len(), 4);
        assert!(titles(&store, "nothing").is_empty());
    }

    #[test]
    fn untagged_downloads_are_listed_but_do_not_match_a_search() {
        let temp = TempFolder::new();
        let mut store = temp.open();
        finish(
            &mut store,
            &JobRequest {
                media: MediaMetadata::default(),
                ..song("")
            },
        );
        assert_eq!(store.history("").unwrap().len(), 1);
        assert!(store.history("a").unwrap().is_empty());
    }

    #[test]
    fn history_is_newest_first_and_limited() {
        let temp = TempFolder::new();
        let mut store = temp.open();
        store.db.execute_batch("BEGIN").unwrap();
        let first = finish(&mut store, &song("a"));
        for _ in 0..HISTORY_LIMIT {
            finish(&mut store, &song("a"));
        }
        store
            .db
            .execute("UPDATE jobs SET finished_at = 1000 + id", [])
            .unwrap();
        store
            .db
            .execute("UPDATE jobs SET finished_at = 9000 WHERE id = ?1", [first])
            .unwrap();
        store.db.execute_batch("COMMIT").unwrap();

        let entries = store.history("").unwrap();
        assert_eq!(entries.len() as i64, HISTORY_LIMIT);
        assert_eq!(entries[0].id, first);
        assert!(entries.is_sorted_by(|a, b| a.finished_at > b.finished_at));
    }

    #[test]
    fn set_media_updates_what_is_shown_and_searched() {
        let temp = TempFolder::new();
        let mut store = temp.open();
        let id = finish(&mut store, &song("old"));
        store.set_media(id, &song("new")).unwrap();
        assert!(titles(&store, "old").is_empty());
        assert_eq!(titles(&store, "new"), ["new"]);
    }

    #[test]
    fn removed_ids_are_not_reused_and_unknown_ids_are_ignored() {
        let temp = TempFolder::new();
        let mut store = temp.open();
        let id = store.add(&song("a")).unwrap();
        store.remove(id).unwrap();
        store.remove(id).unwrap();
        store.set_status(id, &JobStatus::Paused).unwrap();
        store.set_status(id, &JobStatus::Done("a".into())).unwrap();
        store.set_media(id, &song("b")).unwrap();
        assert!(store.unfinished().unwrap().is_empty());
        assert!(store.history("").unwrap().is_empty());
        drop(store);
        assert!(temp.open().add(&song("a")).unwrap() > id);
    }

    #[test]
    fn repeated_progress_does_not_write() {
        let temp = TempFolder::new();
        let mut store = temp.open();
        let id = store.add(&song("a")).unwrap();
        store
            .set_status(id, &JobStatus::Downloading(Progress::default()))
            .unwrap();

        let other = Connection::open(temp.file()).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        // Any write would now fail as locked.
        store.db.busy_timeout(Duration::ZERO).unwrap();
        let progress = Progress {
            downloaded: 10,
            ..Progress::default()
        };
        store
            .set_status(id, &JobStatus::Downloading(progress))
            .unwrap();
        let error = store.set_status(id, &JobStatus::Converting).unwrap_err();
        assert!(
            error.to_string().contains("another program is using them"),
            "{error}"
        );
    }

    #[test]
    fn media_saved_before_playlists_existed_still_loads() {
        let temp = TempFolder::new();
        let mut store = temp.open();
        store.add(&song("a")).unwrap();
        finish(&mut store, &song("b"));
        let changed = store.db.execute(
            "UPDATE jobs SET media = json_remove(media, '$.playlist')",
            [],
        );
        assert_eq!(changed, Ok(2));
        drop(store);

        let store = temp.open();
        let (job, past) = (store.unfinished().unwrap(), store.history("").unwrap());
        for media in [&job[0].request.media, &past[0].request.media] {
            assert_eq!(media.playlist, None);
            assert_eq!(media.artist.as_deref(), Some("Björk"));
        }
    }

    #[test]
    fn newer_database_is_refused_and_left_alone() {
        let temp = TempFolder::new();
        std::fs::create_dir_all(&temp.0).unwrap();
        let db = Connection::open(temp.file()).unwrap();
        db.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        drop(db);
        let before = std::fs::read(temp.file()).unwrap();

        let error = Store::open(&temp.file()).err().unwrap();
        assert!(error.to_string().contains("Update Sona"), "{error}");
        assert_eq!(std::fs::read(temp.file()).unwrap(), before);
    }

    #[test]
    fn damaged_file_is_reported_and_left_alone() {
        let temp = TempFolder::new();
        std::fs::create_dir_all(&temp.0).unwrap();
        let junk = b"this is not a database ".repeat(100);
        std::fs::write(temp.file(), &junk).unwrap();

        let error = Store::open(&temp.file()).err().unwrap();
        assert!(error.to_string().contains("is damaged"), "{error}");
        assert_eq!(std::fs::read(temp.file()).unwrap(), junk);
    }

    #[test]
    fn uses_wal() {
        let temp = TempFolder::new();
        let mode: String = temp
            .open()
            .db
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
    }
}
