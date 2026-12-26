//! The types shared by the engine and whatever drives it.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub type JobId = i64;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaMetadata {
    pub id: String,
    /// The page the media came from, and what a re-download uses.
    pub url: String,
    pub title: Option<String>,
    /// The tagged artist, or the uploader when the site has no artist.
    pub artist: Option<String>,
    pub album: Option<String>,
    pub track: Option<u32>,
    pub seconds: Option<f64>,
    pub thumbnail: Option<String>,
    pub site: String,
    /// The playlist or album page this was added from.
    pub playlist: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FormatPreset {
    #[default]
    M4a,
    Mp3,
    Opus,
    Flac,
    Wav,
    /// Video with sound, as mp4.
    Video,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    #[default]
    Best,
    Kbps320,
    Kbps192,
    Kbps128,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchSite {
    #[default]
    YouTube,
    SoundCloud,
}

impl FormatPreset {
    pub const ALL: [Self; 6] = [
        Self::M4a,
        Self::Mp3,
        Self::Opus,
        Self::Flac,
        Self::Wav,
        Self::Video,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::M4a => "M4A",
            Self::Mp3 => "MP3",
            Self::Opus => "Opus",
            Self::Flac => "FLAC",
            Self::Wav => "WAV",
            Self::Video => "Video",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::M4a => "m4a",
            Self::Mp3 => "mp3",
            Self::Opus => "opus",
            Self::Flac => "flac",
            Self::Wav => "wav",
            Self::Video => "mp4",
        }
    }

    /// FLAC and WAV are lossless and video keeps its own sound, so a bitrate means nothing for them.
    pub fn has_quality(self) -> bool {
        matches!(self, Self::M4a | Self::Mp3 | Self::Opus)
    }
}

impl Quality {
    pub const ALL: [Self; 4] = [Self::Best, Self::Kbps320, Self::Kbps192, Self::Kbps128];

    pub fn label(self) -> &'static str {
        match self {
            Self::Best => "Best",
            Self::Kbps320 => "320 kbps",
            Self::Kbps192 => "192 kbps",
            Self::Kbps128 => "128 kbps",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Progress {
    /// 0.0 to 1.0, when the size is known.
    pub fraction: Option<f32>,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub bytes_per_second: Option<f64>,
    pub eta_seconds: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum JobStatus {
    Waiting,
    Downloading(Progress),
    /// ffmpeg is converting, tagging or adding cover art.
    Converting,
    /// Waiting to try again after a temporary error.
    Retrying {
        attempt: u32,
        in_seconds: u64,
    },
    Paused,
    Done(PathBuf),
    Failed(String),
    Cancelled,
}

impl JobStatus {
    /// Holds one of the download slots.
    pub fn is_active(&self) -> bool {
        matches!(
            self,
            Self::Downloading(_) | Self::Converting | Self::Retrying { .. }
        )
    }

    /// Nothing more happens unless the user asks.
    pub fn is_finished(&self) -> bool {
        matches!(self, Self::Done(_) | Self::Failed(_) | Self::Cancelled)
    }
}

/// What to download and how, before it has an ID.
#[derive(Debug, Clone, PartialEq)]
pub struct JobRequest {
    pub media: MediaMetadata,
    pub format: FormatPreset,
    pub quality: Quality,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DownloadJob {
    pub id: JobId,
    pub request: JobRequest,
    pub status: JobStatus,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEntry {
    pub id: JobId,
    pub request: JobRequest,
    pub path: PathBuf,
    /// Seconds since 1970, UTC.
    pub finished_at: i64,
    /// The file was gone when the list was read.
    pub missing: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ToolStatus {
    /// Checking, downloading or installing, with a message for the user.
    Working(String),
    Ready {
        ytdlp: String,
        ffmpeg: String,
        warning: Option<String>,
    },
    Failed(String),
}

/// Everything the engine tells its front end.
#[derive(Debug, Clone, PartialEq)]
pub enum QueueEvent {
    Added(DownloadJob),
    Status(JobId, JobStatus),
    Metadata(JobId, MediaMetadata),
    Removed(JobId),
    Tools(ToolStatus),
    /// Links are being looked up, or have finished being looked up.
    Resolving(bool),
    SearchResults {
        query: String,
        results: Vec<MediaMetadata>,
    },
    History(Vec<HistoryEntry>),
    /// The cover at this `thumbnail` address is saved at `path`. Sent once per address.
    Art {
        url: String,
        path: PathBuf,
    },
    ConfigSaved(super::Config),
    /// A problem that belongs to no single job.
    Problem(String),
}

/// What the front end can ask for. `Engine::send` never blocks.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Links, or words to search for, exactly as typed.
    Submit {
        text: String,
        format: FormatPreset,
        quality: Quality,
        site: SearchSite,
    },
    Add(JobRequest),
    Pause(JobId),
    Resume(JobId),
    Cancel(JobId),
    Retry(JobId),
    RetryFailed,
    ClearFinished,
    /// Finished downloads whose title, artist or album contains the text.
    SearchHistory(String),
    ForgetHistory(JobId),
    SaveConfig(super::Config),
    RetryTools,
}
