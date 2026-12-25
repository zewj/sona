//! Installs and updates Sona's own yt-dlp and ffmpeg.

use crate::config::Paths;
use crate::{Config, Error, Result, ToolStatus};
use sha2::{Digest, Sha256};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::{Duration, Instant};
use tokio::fs;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

const YTDLP_RELEASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";
const FFMPEG_VERSION: &str = "https://www.gyan.dev/ffmpeg/builds/release-version";
const FFMPEG_ZIP: &str = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";

const YTDLP_ASSET: &str = if cfg!(windows) {
    "yt-dlp.exe"
} else if cfg!(target_os = "macos") {
    "yt-dlp_macos"
} else if cfg!(target_arch = "aarch64") {
    "yt-dlp_linux_aarch64"
} else {
    "yt-dlp_linux"
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const STALL_TIMEOUT: Duration = Duration::from_secs(30);
const UPDATE_TIMEOUT: Duration = Duration::from_secs(180);
// The first run can be slow while antivirus scans a new file.
const VERSION_TIMEOUT: Duration = Duration::from_secs(60);
const REPORT_EVERY: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, PartialEq)]
pub struct ToolPaths {
    pub ytdlp: PathBuf,
    /// The ffmpeg program or its folder. `None` when it is on PATH.
    pub ffmpeg: Option<PathBuf>,
}

/// Installs what is missing and updates what is old, reporting as it goes and ending with `Ready`.
/// A failed update is a warning when an installed copy still works.
pub async fn prepare(
    paths: &Paths,
    config: &Config,
    report: &(dyn Fn(ToolStatus) + Send + Sync),
) -> Result<ToolPaths> {
    let setup = Setup {
        paths,
        proxy: config.proxy.trim(),
        client: client(config.proxy.trim(), true)?,
        report,
    };
    let ytdlp = match custom(&config.ytdlp_path) {
        Some(path) => setup.custom_ytdlp(path).await?,
        None => setup.own_ytdlp().await?,
    };
    let ffmpeg = match custom(&config.ffmpeg_path) {
        Some(path) => setup.custom_ffmpeg(path).await?,
        None if cfg!(windows) => setup.own_ffmpeg().await?,
        None => setup.system_ffmpeg().await?,
    };
    let warnings: Vec<_> = [ytdlp.warning, ffmpeg.warning]
        .into_iter()
        .flatten()
        .collect();
    report(ToolStatus::Ready {
        ytdlp: ytdlp.version,
        ffmpeg: ffmpeg.version,
        warning: (!warnings.is_empty()).then(|| warnings.join(" ")),
    });
    Ok(ToolPaths {
        ytdlp: ytdlp.path,
        ffmpeg: ffmpeg.path,
    })
}

struct Tool<P> {
    path: P,
    version: String,
    warning: Option<String>,
}

struct Setup<'a> {
    paths: &'a Paths,
    proxy: &'a str,
    client: reqwest::Client,
    report: &'a (dyn Fn(ToolStatus) + Send + Sync),
}

impl Setup<'_> {
    fn working(&self, message: impl Into<String>) {
        (self.report)(ToolStatus::Working(message.into()));
    }

    async fn custom_ytdlp(&self, path: &Path) -> Result<Tool<PathBuf>> {
        self.working("Checking yt-dlp");
        let version = ytdlp_version(path)
            .await
            .ok_or_else(|| custom_broken("yt-dlp", path))?;
        Ok(Tool {
            path: path.into(),
            version,
            warning: None,
        })
    }

    async fn own_ytdlp(&self) -> Result<Tool<PathBuf>> {
        let path = self.paths.bin.join(if cfg!(windows) {
            "yt-dlp.exe"
        } else {
            "yt-dlp"
        });
        if path.exists() {
            self.working("Checking for a new yt-dlp");
            let updated = self.update_ytdlp(&path).await;
            // A copy that no longer runs falls through to a fresh install.
            if let Some(version) = ytdlp_version(&path).await {
                let warning = updated.err().map(|e| not_updated("yt-dlp", &version, &e));
                return Ok(Tool {
                    path,
                    version,
                    warning,
                });
            }
        }
        self.install_ytdlp(&path).await?;
        let version = ytdlp_version(&path)
            .await
            .ok_or_else(|| install_broken("yt-dlp"))?;
        Ok(Tool {
            path,
            version,
            warning: None,
        })
    }

    async fn update_ytdlp(&self, path: &Path) -> std::result::Result<(), String> {
        let mut args = vec!["--ignore-config", "--socket-timeout", "10", "-U"];
        if !self.proxy.is_empty() {
            args.extend(["--proxy", self.proxy]);
        }
        let output = output(path, &args, UPDATE_TIMEOUT).await?;
        if output.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let last = stderr.lines().rev().find(|line| !line.trim().is_empty());
        Err(last.unwrap_or("the update stopped early").trim().to_owned())
    }

    async fn install_ytdlp(&self, path: &Path) -> Result<()> {
        self.working("Downloading yt-dlp");
        let sums = self.text(&format!("{YTDLP_RELEASE}/SHA2-256SUMS")).await?;
        let sha = listed_checksum(&sums, YTDLP_ASSET).ok_or_else(|| no_checksum("yt-dlp"))?;
        let part = self.part("yt-dlp");
        self.download(
            "yt-dlp",
            &format!("{YTDLP_RELEASE}/{YTDLP_ASSET}"),
            &sha,
            &part,
        )
        .await?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::Permissions::from_mode(0o755);
            fs::set_permissions(&part, mode)
                .await
                .map_err(|e| Error::file(&part, e))?;
        }
        self.install(&part, path).await
    }

    async fn custom_ffmpeg(&self, path: &Path) -> Result<Tool<Option<PathBuf>>> {
        self.working("Checking ffmpeg");
        let program = if path.is_dir() {
            path.join(exe("ffmpeg"))
        } else {
            path.into()
        };
        let version = ffmpeg_version(&program)
            .await
            .ok_or_else(|| custom_broken("ffmpeg", path))?;
        Ok(Tool {
            path: Some(path.into()),
            version,
            warning: None,
        })
    }

    async fn system_ffmpeg(&self) -> Result<Tool<Option<PathBuf>>> {
        self.working("Checking ffmpeg");
        let fix = if cfg!(target_os = "macos") {
            "Install it with \"brew install ffmpeg\", then try again."
        } else {
            "Install ffmpeg with your package manager, then try again."
        };
        if ffmpeg_version(Path::new("ffprobe")).await.is_some()
            && let Some(version) = ffmpeg_version(Path::new("ffmpeg")).await
        {
            return Ok(Tool {
                path: None,
                version,
                warning: None,
            });
        }
        Err(Error::MissingTool {
            tool: "ffmpeg",
            fix: fix.into(),
        })
    }

    async fn own_ffmpeg(&self) -> Result<Tool<Option<PathBuf>>> {
        self.working("Checking for a new ffmpeg");
        let working = self.own_ffmpeg_version().await;
        let recorded = match working {
            Some(_) => fs::read_to_string(self.ffmpeg_record()).await.ok(),
            None => None,
        };
        let updated = self.update_ffmpeg(recorded.as_deref()).await;
        if working.is_none() {
            updated.clone()?;
        }
        let version = self
            .own_ffmpeg_version()
            .await
            .ok_or_else(|| install_broken("ffmpeg"))?;
        let warning = updated
            .err()
            .map(|e| not_updated("ffmpeg", &version, &e.to_string()));
        Ok(Tool {
            path: Some(self.paths.bin.clone()),
            version,
            warning,
        })
    }

    async fn own_ffmpeg_version(&self) -> Option<String> {
        ffmpeg_version(&self.paths.bin.join(exe("ffprobe"))).await?;
        ffmpeg_version(&self.paths.bin.join(exe("ffmpeg"))).await
    }

    fn ffmpeg_record(&self) -> PathBuf {
        self.paths.bin.join("ffmpeg-version.txt")
    }

    async fn update_ffmpeg(&self, recorded: Option<&str>) -> Result<()> {
        let latest = self.text(FFMPEG_VERSION).await?;
        if is_current(recorded, &latest) {
            return Ok(());
        }
        let sha = self.text(&format!("{FFMPEG_ZIP}.sha256")).await?;
        let sha = checksum(&sha).ok_or_else(|| no_checksum("ffmpeg"))?;
        let zip = self.part("ffmpeg.zip");
        self.download("ffmpeg", FFMPEG_ZIP, &sha, &zip).await?;

        self.working("Installing ffmpeg");
        let programs = ["ffmpeg.exe", "ffprobe.exe"].map(|name| (name, self.part(name)));
        let unpacked = {
            let (zip, programs) = (zip.clone(), programs.clone());
            tokio::task::spawn_blocking(move || {
                programs
                    .iter()
                    .try_for_each(|(name, to)| extract(&zip, name, to))
            })
            .await
            .unwrap_or_else(|e| Err(Error::file(&self.paths.bin, e)))
        };
        let _ = fs::remove_file(&zip).await;
        let installed = match unpacked {
            Ok(()) => self.install_ffmpeg(&programs, latest.trim()).await,
            Err(e) => Err(e),
        };
        if installed.is_err() {
            for (_, part) in &programs {
                let _ = fs::remove_file(part).await;
            }
        }
        installed
    }

    async fn install_ffmpeg(&self, programs: &[(&str, PathBuf)], version: &str) -> Result<()> {
        // The record goes first and comes back last, so an interrupted install repeats.
        let record = self.ffmpeg_record();
        let _ = fs::remove_file(&record).await;
        for (name, part) in programs {
            self.install(part, &self.paths.bin.join(name)).await?;
        }
        self.own_ffmpeg_version()
            .await
            .ok_or_else(|| install_broken("ffmpeg"))?;
        fs::write(&record, version)
            .await
            .map_err(|e| Error::file(&record, e))
    }

    /// A temporary file beside `bin`, so a rename can move it into place.
    fn part(&self, name: &str) -> PathBuf {
        self.paths.bin.with_file_name(format!("{name}.part"))
    }

    async fn install(&self, part: &Path, to: &Path) -> Result<()> {
        fs::create_dir_all(&self.paths.bin)
            .await
            .map_err(|e| Error::file(&self.paths.bin, e))?;
        let moved = fs::rename(part, to).await.map_err(|e| Error::file(to, e));
        if moved.is_err() {
            let _ = fs::remove_file(part).await;
        }
        moved
    }

    async fn get(&self, url: &str) -> Result<reqwest::Response> {
        let response = self.client.get(url).send().await.map_err(network)?;
        response.error_for_status().map_err(network)
    }

    async fn text(&self, url: &str) -> Result<String> {
        self.get(url).await?.text().await.map_err(network)
    }

    async fn download(&self, tool: &'static str, url: &str, sha: &str, to: &Path) -> Result<()> {
        let result = match self.save(tool, url, to).await {
            Ok(actual) if actual == sha => Ok(()),
            Ok(_) => Err(Error::Checksum(tool)),
            Err(e) => Err(e),
        };
        if result.is_err() {
            let _ = fs::remove_file(to).await;
        }
        result
    }

    /// Returns the SHA-256 of what it saved.
    async fn save(&self, tool: &str, url: &str, to: &Path) -> Result<String> {
        let mut response = self.get(url).await?;
        let total = response.content_length();
        let on_disk = |e: std::io::Error| Error::file(to, e);
        if let Some(folder) = to.parent() {
            fs::create_dir_all(folder)
                .await
                .map_err(|e| Error::file(folder, e))?;
        }
        let mut file = fs::File::create(to).await.map_err(on_disk)?;
        let mut hash = Sha256::new();
        let mut done = 0;
        let mut reported: Option<Instant> = None;
        while let Some(chunk) = response.chunk().await.map_err(network)? {
            file.write_all(&chunk).await.map_err(on_disk)?;
            hash.update(&chunk);
            done += chunk.len() as u64;
            if reported.is_none_or(|at| at.elapsed() >= REPORT_EVERY) {
                self.working(progress(tool, done, total));
                reported = Some(Instant::now());
            }
        }
        file.sync_all().await.map_err(on_disk)?;
        Ok(hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect())
    }
}

pub(crate) fn client(proxy: &str, https_only: bool) -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .https_only(https_only)
        .user_agent(concat!("sona/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(STALL_TIMEOUT);
    if !proxy.is_empty() {
        let bad = |_| Error::Input("The proxy address isn't valid. Check it in Settings.".into());
        builder = builder.proxy(reqwest::Proxy::all(proxy).map_err(bad)?);
    }
    builder.build().map_err(network)
}

/// Gives the root cause, without the address, which can hold a signed link.
pub(crate) fn network(error: reqwest::Error) -> Error {
    let error = error.without_url();
    let mut cause: &dyn std::error::Error = &error;
    while let Some(source) = cause.source() {
        cause = source;
    }
    Error::Network(cause.to_string())
}

fn custom(path: &Option<PathBuf>) -> Option<&Path> {
    path.as_deref().filter(|path| !path.as_os_str().is_empty())
}

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn custom_broken(tool: &'static str, path: &Path) -> Error {
    let fix = format!(
        "Nothing usable at {}. Check the path in Settings.",
        path.display()
    );
    Error::MissingTool { tool, fix }
}

fn install_broken(tool: &'static str) -> Error {
    let fix = "The downloaded copy doesn't run here. Set the path to your own copy in Settings.";
    Error::MissingTool {
        tool,
        fix: fix.into(),
    }
}

fn no_checksum(tool: &str) -> Error {
    Error::Source(format!(
        "The {tool} download has no checksum to compare with. Try again later."
    ))
}

fn not_updated(tool: &str, version: &str, reason: &str) -> String {
    tracing::warn!("{tool} update failed: {reason}");
    format!(
        "Couldn't update {tool}, so Sona is using version {version}. It will try again at the next start."
    )
}

fn progress(tool: &str, done: u64, total: Option<u64>) -> String {
    let mb = |bytes: u64| bytes / 1_000_000;
    match total {
        Some(total) => format!("Downloading {tool}: {} of {} MB", mb(done), mb(total)),
        None => format!("Downloading {tool}: {} MB", mb(done)),
    }
}

async fn output<A: AsRef<OsStr>>(
    program: &Path,
    args: &[A],
    limit: Duration,
) -> std::result::Result<Output, String> {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    match tokio::time::timeout(limit, command.output()).await {
        Ok(output) => output.map_err(|e| e.to_string()),
        Err(_) => Err("it took too long".into()),
    }
}

async fn first_line(program: &Path, args: &[&str]) -> Option<String> {
    let output = output(program, args, VERSION_TIMEOUT).await.ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().next()?.trim();
    (output.status.success() && !line.is_empty()).then(|| line.to_owned())
}

async fn ytdlp_version(program: &Path) -> Option<String> {
    first_line(program, &["--ignore-config", "--version"]).await
}

async fn ffmpeg_version(program: &Path) -> Option<String> {
    version_word(&first_line(program, &["-version"]).await?)
}

/// `ffmpeg version 8.0-essentials_build Copyright ...` gives `8.0-essentials_build`.
fn version_word(line: &str) -> Option<String> {
    line.split_once(" version ")?
        .1
        .split_whitespace()
        .next()
        .map(str::to_owned)
}

fn is_current(recorded: Option<&str>, latest: &str) -> bool {
    recorded.is_some_and(|recorded| recorded.trim() == latest.trim())
}

/// The checksum that starts `text`.
fn checksum(text: &str) -> Option<String> {
    let word = text.split_whitespace().next()?;
    let valid = word.len() == 64 && word.bytes().all(|b| b.is_ascii_hexdigit());
    valid.then(|| word.to_ascii_lowercase())
}

/// Finds `file` in a list of `<sha256>  <name>` lines.
fn listed_checksum(list: &str, file: &str) -> Option<String> {
    let line = list.lines().find(|line| {
        line.split_whitespace()
            .nth(1)
            .is_some_and(|name| name.trim_start_matches('*') == file)
    })?;
    checksum(line)
}

/// Unpacks `<any folder>/bin/<name>` to `to`.
fn extract(zip: &Path, name: &str, to: &Path) -> Result<()> {
    let in_zip = |e: zip::result::ZipError| Error::file(zip, e);
    let file = std::fs::File::open(zip).map_err(|e| Error::file(zip, e))?;
    let mut archive = zip::ZipArchive::new(file).map_err(in_zip)?;
    let suffix = format!("/bin/{name}");
    let entry = archive
        .file_names()
        .flatten()
        .find(|entry| entry.ends_with(&suffix));
    let entry = entry.map(|entry| entry.into_owned());
    let entry = entry.ok_or_else(|| Error::file(zip, format!("{name} isn't in it")))?;
    let mut from = archive.by_name(&entry).map_err(in_zip)?;
    let mut out = std::fs::File::create(to).map_err(|e| Error::file(to, e))?;
    std::io::copy(&mut from, &mut out).map_err(|e| Error::file(to, e))?;
    out.sync_all().map_err(|e| Error::file(to, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DEFAULT_TEMPLATE;
    use crate::{FormatPreset, Quality, SearchSite};
    use std::io::Write;
    use std::sync::Mutex;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("sona-tools-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn config(proxy: &str) -> Config {
        Config {
            output_dir: PathBuf::new(),
            template: DEFAULT_TEMPLATE.into(),
            format: FormatPreset::Mp3,
            quality: Quality::Best,
            search_site: SearchSite::YouTube,
            max_downloads: 1,
            proxy: proxy.into(),
            ytdlp_path: None,
            ffmpeg_path: None,
        }
    }

    #[test]
    fn finds_the_checksum_of_the_exact_file() {
        let (a, b) = ("a".repeat(64), "B".repeat(64));
        let list = format!("{a}  yt-dlp\n{b} *yt-dlp.exe\nshort  yt-dlp_linux\n");
        assert_eq!(listed_checksum(&list, "yt-dlp"), Some(a));
        assert_eq!(listed_checksum(&list, "yt-dlp.exe"), Some("b".repeat(64)));
        assert_eq!(listed_checksum(&list, "yt-dlp_linux"), None);
        assert_eq!(listed_checksum(&list, "yt-dlp_macos"), None);
    }

    #[test]
    fn rejects_a_checksum_that_is_not_one() {
        assert_eq!(
            checksum(&format!("{}\n", "0".repeat(64))),
            Some("0".repeat(64))
        );
        assert_eq!(checksum("<html>"), None);
        assert_eq!(checksum(&"z".repeat(64)), None);
        assert_eq!(checksum(""), None);
    }

    #[test]
    fn compares_and_reads_versions() {
        assert!(is_current(Some("8.0\n"), "8.0"));
        assert!(!is_current(Some("8.0"), "8.0.1"));
        assert!(!is_current(None, "8.0"));
        let line = "ffmpeg version 8.0-essentials_build-www.gyan.dev Copyright (c) 2000-2025";
        assert_eq!(
            version_word(line).as_deref(),
            Some("8.0-essentials_build-www.gyan.dev")
        );
        assert_eq!(version_word("something else"), None);
    }

    #[test]
    fn progress_is_in_megabytes() {
        assert_eq!(
            progress("ffmpeg", 12_400_000, Some(119_467_219)),
            "Downloading ffmpeg: 12 of 119 MB"
        );
        assert_eq!(
            progress("yt-dlp", 3_000_000, None),
            "Downloading yt-dlp: 3 MB"
        );
    }

    #[test]
    fn unpacks_only_the_named_program() {
        let folder = Folder::new("zip");
        let zip = folder.0.join("a.zip");
        let mut writer = zip::ZipWriter::new(std::fs::File::create(&zip).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, body) in [("x/doc/ffmpeg.exe", "doc"), ("x/bin/ffmpeg.exe", "program")] {
            writer.start_file(name, options).unwrap();
            writer.write_all(body.as_bytes()).unwrap();
        }
        writer.finish().unwrap();

        let to = folder.0.join("ffmpeg.exe");
        extract(&zip, "ffmpeg.exe", &to).unwrap();
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "program");
        assert!(extract(&zip, "ffprobe.exe", &folder.0.join("none")).is_err());
        assert!(!folder.0.join("none").exists());
    }

    #[tokio::test]
    async fn a_bad_custom_path_is_named_in_the_error() {
        let folder = Folder::new("custom");
        let missing = folder.0.join("nope");
        let config = Config {
            ytdlp_path: Some(missing.clone()),
            ..config("")
        };
        let error = prepare(&Paths::in_folder(&folder.0), &config, &|_| {})
            .await
            .unwrap_err();
        assert!(matches!(&error, Error::MissingTool { tool: "yt-dlp", .. }));
        assert!(error.to_string().contains(&missing.display().to_string()));
    }

    #[test]
    fn a_bad_proxy_is_an_input_error() {
        assert!(matches!(client("http://", true), Err(Error::Input(_))));
        assert!(client("socks5://127.0.0.1:1080", true).is_ok());
    }

    /// Downloads about 140 MB.
    #[tokio::test]
    #[ignore]
    async fn installs_updates_and_starts_offline() {
        let folder = Folder::new("live");
        let paths = Paths::in_folder(&folder.0);
        let seen = Mutex::new(Vec::new());
        let report = |status| seen.lock().unwrap().push(status);
        let downloads = |seen: &[ToolStatus]| {
            let is = |s: &&ToolStatus| matches!(s, ToolStatus::Working(m) if m.starts_with("Downloading"));
            seen.iter().filter(is).count()
        };

        let start = Instant::now();
        let tools = prepare(&paths, &config(""), &report).await.unwrap();
        let first = std::mem::take(&mut *seen.lock().unwrap());
        println!(
            "install {:?}, {} reports, {:?}",
            start.elapsed(),
            first.len(),
            first.last()
        );
        assert!(tools.ytdlp.exists());
        assert!(matches!(
            first.last(),
            Some(ToolStatus::Ready { warning: None, .. })
        ));
        assert!(downloads(&first) > 1);

        let start = Instant::now();
        assert_eq!(prepare(&paths, &config(""), &report).await.unwrap(), tools);
        let second = std::mem::take(&mut *seen.lock().unwrap());
        println!("update {:?}, {second:?}", start.elapsed());
        assert_eq!(downloads(&second), 0);
        assert!(matches!(
            second.last(),
            Some(ToolStatus::Ready { warning: None, .. })
        ));

        // Nothing listens on this port, which stands in for being offline.
        let start = Instant::now();
        assert_eq!(
            prepare(&paths, &config("http://127.0.0.1:9"), &report)
                .await
                .unwrap(),
            tools
        );
        let third = std::mem::take(&mut *seen.lock().unwrap());
        println!("offline {:?}, {:?}", start.elapsed(), third.last());
        assert!(matches!(
            third.last(),
            Some(ToolStatus::Ready {
                warning: Some(_),
                ..
            })
        ));
        assert!(start.elapsed() < Duration::from_secs(30));

        let left: Vec<_> = std::fs::read_dir(&folder.0)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, ["bin"]);
    }
}
