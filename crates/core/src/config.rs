use crate::{Error, FormatPreset, Quality, Result, SearchSite, naming};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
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
    /// `None` to let Sona install and update its own copy.
    pub ytdlp_path: Option<PathBuf>,
    /// The program or its folder. `None` to let Sona find or install one.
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
    /// Cover images, named after their address.
    pub art: PathBuf,
}

impl Paths {
    pub fn in_folder(root: &Path) -> Self {
        Self {
            config: root.join("config.toml"),
            database: root.join("sona.db"),
            bin: root.join("bin"),
            work: root.join("work"),
            art: root.join("art"),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            output_dir: dirs::audio_dir()
                .or_else(dirs::home_dir)
                .unwrap_or_else(|| ".".into()),
            template: DEFAULT_TEMPLATE.into(),
            format: FormatPreset::default(),
            quality: Quality::default(),
            search_site: SearchSite::default(),
            max_downloads: 3,
            proxy: String::new(),
            ytdlp_path: None,
            ffmpeg_path: None,
        }
    }
}

impl Config {
    /// A missing file gives the defaults. A broken one is an error, never overwritten.
    pub fn load(path: &Path) -> Result<Self> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(Error::file(path, error)),
        };
        toml::from_str(&text).map_err(|error| {
            // Only the message: the full error quotes the file, and a proxy can hold a password.
            let line = error
                .span()
                .and_then(|span| text.get(..span.start))
                .map(|before| format!("line {}: ", before.matches('\n').count() + 1))
                .unwrap_or_default();
            let message = error.message();
            Error::file(
                path,
                format!("{line}{message}. Fix or delete the file, then open Sona again."),
            )
        })
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let text = toml::to_string_pretty(self).map_err(|error| Error::file(path, error))?;
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(|error| Error::file(folder, error))?;
        }
        let temporary = path.with_extension("toml.tmp");
        write_synced(&temporary, &text)
            .and_then(|()| fs::rename(&temporary, path))
            .map_err(|error| {
                let _ = fs::remove_file(&temporary);
                Error::file(path, error)
            })
    }

    /// Checks everything the settings screen lets people type.
    pub fn validate(&self) -> Result<()> {
        if !self.output_dir.is_absolute() {
            return Err(Error::Input(
                "The download folder must be a full path. Choose a folder.".into(),
            ));
        }
        if !(1..=8).contains(&self.max_downloads) {
            return Err(Error::Input(
                "Downloads at once must be between 1 and 8.".into(),
            ));
        }
        check_proxy(&self.proxy)?;
        if let Some(path) = &self.ytdlp_path
            && !path.is_file()
        {
            return Err(missing_tool("yt-dlp", path));
        }
        if let Some(path) = &self.ffmpeg_path
            && !path.exists()
        {
            return Err(missing_tool("ffmpeg", path));
        }
        naming::check(&self.template)
    }
}

fn write_synced(path: &Path, text: &str) -> std::io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

fn missing_tool(tool: &str, path: &Path) -> Error {
    Error::Input(format!(
        "There is no {tool} at {}. Choose another file, or clear the field to use Sona's own copy.",
        path.display()
    ))
}

fn check_proxy(proxy: &str) -> Result<()> {
    if proxy.is_empty() {
        return Ok(());
    }
    // Url also accepts padding and a missing "//", which yt-dlp does not.
    let strict = proxy.contains("://") && !proxy.contains(char::is_whitespace);
    let valid = reqwest::Url::parse(proxy).is_ok_and(|url| {
        matches!(
            url.scheme(),
            "http" | "https" | "socks4" | "socks5" | "socks5h"
        ) && url.host_str().is_some_and(|host| !host.is_empty())
    });
    if strict && valid {
        return Ok(());
    }
    Err(Error::Input(
        "The proxy must be an http, https, socks4, socks5 or socks5h address, such as socks5://127.0.0.1:1080. Leave it empty for none.".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("sona-config-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn valid() -> Config {
        Config {
            output_dir: std::env::temp_dir(),
            ..Config::default()
        }
    }

    fn message(config: Config) -> String {
        match config.validate() {
            Err(Error::Input(message)) => message,
            other => panic!("expected an input error, got {other:?}"),
        }
    }

    #[test]
    fn missing_file_gives_defaults() {
        let folder = Folder::new("missing");
        let config = Config::load(&folder.0.join("config.toml")).unwrap();
        assert_eq!(config, Config::default());
        assert_eq!(config.template, DEFAULT_TEMPLATE);
        assert_eq!(config.max_downloads, 3);
    }

    #[test]
    fn partial_file_keeps_other_defaults() {
        let folder = Folder::new("partial");
        let path = folder.0.join("config.toml");
        fs::write(&path, "max_downloads = 5\nformat = \"flac\"\n").unwrap();
        let expected = Config {
            max_downloads: 5,
            format: FormatPreset::Flac,
            ..Config::default()
        };
        assert_eq!(Config::load(&path).unwrap(), expected);
    }

    #[test]
    fn broken_file_is_named_and_left_alone() {
        let folder = Folder::new("broken");
        let path = folder.0.join("config.toml");
        let text = "max_downloads = 5\nproxy = \"http://me:secret@host\" oops\n";
        fs::write(&path, text).unwrap();
        let error = Config::load(&path).unwrap_err();
        assert!(
            matches!(&error, Error::File { path: named, .. } if *named == path.display().to_string())
        );
        assert!(error.to_string().contains("line 2"), "{error}");
        assert!(!error.to_string().contains("secret"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn save_creates_the_folder_replaces_and_round_trips() {
        let folder = Folder::new("save");
        let path = folder.0.join("new/config.toml");
        Config::default().save(&path).unwrap();
        let changed = Config {
            quality: Quality::Kbps320,
            search_site: SearchSite::SoundCloud,
            proxy: "socks5://127.0.0.1:1080".into(),
            ffmpeg_path: Some("tools/ffmpeg".into()),
            ..valid()
        };
        changed.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), changed);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn failed_save_leaves_no_temporary_file() {
        let folder = Folder::new("failed");
        let path = folder.0.join("config.toml");
        fs::create_dir_all(path.join("inside")).unwrap();
        assert!(matches!(
            Config::default().save(&path),
            Err(Error::File { .. })
        ));
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 1);
    }

    #[test]
    fn validate_names_the_bad_field() {
        let relative = Config {
            output_dir: "Music".into(),
            ..valid()
        };
        assert!(message(relative).contains("download folder"));
        for max_downloads in [0, 9] {
            let config = Config {
                max_downloads,
                ..valid()
            };
            assert!(message(config).contains("between 1 and 8"));
        }
        for max_downloads in [1, 8] {
            let config = Config {
                max_downloads,
                proxy: "nope".into(),
                ..valid()
            };
            assert!(message(config).contains("proxy"));
        }
        let missing = std::env::temp_dir().join("sona-no-such-tool");
        let ytdlp = Config {
            ytdlp_path: Some(missing.clone()),
            ..valid()
        };
        assert!(message(ytdlp).contains("yt-dlp"));
        let ffmpeg = Config {
            ytdlp_path: Some(std::env::current_exe().unwrap()),
            ffmpeg_path: Some(missing),
            ..valid()
        };
        assert!(message(ffmpeg).contains("ffmpeg"));
    }

    #[test]
    fn proxies() {
        for good in [
            "",
            "http://localhost:8080",
            "https://me:pass@proxy.example",
            "socks4://10.0.0.1:1080",
            "socks5://[::1]:1080",
            "socks5h://host:1080",
        ] {
            assert_eq!(check_proxy(good), Ok(()), "{good}");
        }
        for bad in [
            "127.0.0.1:1080",
            "localhost:1080",
            "ftp://host",
            "http://",
            "socks5://",
            "socks5://:1080",
            "http:host",
            " http://host",
            "http://host:99999",
        ] {
            assert!(check_proxy(bad).is_err(), "{bad}");
        }
    }
}
