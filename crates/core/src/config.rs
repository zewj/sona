use crate::{FormatPreset, Quality, Result, SearchSite};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const DEFAULT_TEMPLATE: &str = "{artist}/{album}/{track} - {title}.{ext}";

/// The settings file, `config.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub output_dir: PathBuf,
    pub template: String,
    pub format: FormatPreset,
    pub quality: Quality,
    pub search_site: SearchSite,
    /// 1 to 8.
    pub max_downloads: usize,
    /// Such as `socks5://127.0.0.1:1080`. Empty for none.
    pub proxy: String,
    /// Empty to let Sona install and update its own copy.
    pub ytdlp_path: Option<PathBuf>,
    pub ffmpeg_path: Option<PathBuf>,
}

/// Where Sona keeps its own files.
#[derive(Debug, Clone)]
pub struct Paths {
    pub config: PathBuf,
    pub database: PathBuf,
    /// Sona's own yt-dlp and ffmpeg.
    pub bin: PathBuf,
    /// Unfinished downloads, one folder per job, on the same drive as `bin`.
    pub work: PathBuf,
}

impl Paths {
    pub fn in_folder(root: &Path) -> Self {
        Self {
            config: root.join("config.toml"),
            database: root.join("sona.db"),
            bin: root.join("bin"),
            work: root.join("work"),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        todo!()
    }
}

impl Config {
    /// A missing file gives the defaults. A broken one is an error, never overwritten.
    pub fn load(_path: &Path) -> Result<Self> {
        todo!()
    }

    pub fn save(&self, _path: &Path) -> Result<()> {
        todo!()
    }

    /// Checks everything the settings screen lets people type.
    pub fn validate(&self) -> Result<()> {
        todo!()
    }
}
