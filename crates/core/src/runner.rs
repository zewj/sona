//! Takes one job from link to saved file.

use crate::parse::Line;
use crate::process::{Control, Exit};
use crate::tools::ToolPaths;
use crate::{
    Config, Error, JobRequest, JobStatus, MediaMetadata, Progress, Result, args, ingest, naming,
    parse, process, saving, spotify,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::sync::watch;

const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

pub enum Update {
    Status(JobStatus),
    Metadata(MediaMetadata),
}

/// Runs until `Done`, `Failed`, `Paused` or `Cancelled`, which is returned rather than sent to `update`.
/// Pausing keeps `work` so yt-dlp can continue from it. Every other ending deletes it.
pub async fn run(
    request: &JobRequest,
    tools: &ToolPaths,
    config: &Config,
    work: &Path,
    control: watch::Receiver<Control>,
    update: &(dyn Fn(Update) + Send + Sync),
) -> JobStatus {
    let status = download_and_save(request, tools, config, work, control, update).await;
    if status != JobStatus::Paused
        && let Err(error) = tokio::fs::remove_dir_all(work).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!("couldn't delete {}: {error}", work.display());
    }
    status
}

async fn download_and_save(
    request: &JobRequest,
    tools: &ToolPaths,
    config: &Config,
    work: &Path,
    control: watch::Receiver<Control>,
    update: &(dyn Fn(Update) + Send + Sync),
) -> JobStatus {
    if let Err(error) = tokio::fs::create_dir_all(work).await {
        return JobStatus::Failed(Error::file(work, error).to_string());
    }
    let ytdlp = YtDlp {
        request,
        tools,
        config,
        work,
    };
    let (file, media) =
        match fetch(request, work, control, update, ingest::retry_delay, ytdlp).await {
            Ok(finished) => finished,
            Err(status) => return status,
        };

    let extension = file
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or(request.format.extension());
    let relative = naming::render(&config.template, &media, extension);
    let folder = config.output_dir.clone();
    match tokio::task::spawn_blocking(move || saving::save(&file, &folder, &relative)).await {
        Ok(Ok(path)) => JobStatus::Done(path),
        Ok(Err(error)) => JobStatus::Failed(error.to_string()),
        Err(error) => {
            tracing::error!("saving stopped early: {error}");
            JobStatus::Failed("Couldn't save the finished file. Try the download again.".into())
        }
    }
}

/// One attempt at downloading, apart from the real yt-dlp so tests can stand in for it.
trait Step {
    fn run(
        &mut self,
        control: &mut watch::Receiver<Control>,
        on_line: &mut (dyn FnMut(Line) + Send),
    ) -> impl Future<Output = Result<Exit>> + Send;
}

struct YtDlp<'a> {
    request: &'a JobRequest,
    tools: &'a ToolPaths,
    config: &'a Config,
    work: &'a Path,
}

impl Step for YtDlp<'_> {
    async fn run(
        &mut self,
        control: &mut watch::Receiver<Control>,
        on_line: &mut (dyn FnMut(Line) + Send),
    ) -> Result<Exit> {
        let args = args::download(self.request, self.tools, self.config, self.work);
        let mut on_text = |text: &str| {
            if let Some(line) = parse::line(text) {
                on_line(line);
            }
        };
        match process::run(&self.tools.ytdlp, &args, control, &mut on_text).await? {
            Exit::Failed(stderr) => Err(parse::error(&stderr)),
            exit => Ok(exit),
        }
    }
}

/// Repeats `step` until it leaves a finished file, or gives the status the job ends with.
async fn fetch(
    request: &JobRequest,
    work: &Path,
    mut control: watch::Receiver<Control>,
    update: &(dyn Fn(Update) + Send + Sync),
    retry_delay: fn(&Error, u32) -> Option<Duration>,
    mut step: impl Step,
) -> std::result::Result<(PathBuf, MediaMetadata), JobStatus> {
    let mut media = request.media.clone();
    let mut attempt = 0;
    loop {
        if let Some(status) = stopped(&control) {
            return Err(status);
        }
        let downloading = |progress| update(Update::Status(JobStatus::Downloading(progress)));
        downloading(Progress::default());

        let mut file = None;
        let mut held = None;
        let mut sent = None::<Instant>;
        let mut on_line = |line| match line {
            Line::Metadata(new) => {
                merge(&mut media, new);
                update(Update::Metadata(media.clone()));
            }
            Line::Progress(progress) => {
                if sent.is_some_and(|sent| sent.elapsed() < PROGRESS_INTERVAL) {
                    held = Some(progress);
                } else {
                    held = None;
                    sent = Some(Instant::now());
                    downloading(progress);
                }
            }
            Line::Downloaded => {
                if let Some(progress) = held.take() {
                    downloading(progress);
                }
                update(Update::Status(JobStatus::Converting));
            }
            Line::File(path) => file = Some(work.join(path)),
        };
        let result = step.run(&mut control, &mut on_line).await;
        if let Some(progress) = held {
            downloading(progress);
        }

        let error = match result {
            Ok(Exit::Success) => {
                return match file.or_else(|| newest(work, request.format.extension())) {
                    Some(file) => Ok((file, media)),
                    None => Err(JobStatus::Failed(
                        "yt-dlp finished but left no file. Try the download again.".into(),
                    )),
                };
            }
            Ok(Exit::Stopped(Control::Pause)) => return Err(JobStatus::Paused),
            Ok(Exit::Stopped(_)) => return Err(JobStatus::Cancelled),
            Ok(Exit::Failed(stderr)) => Error::Source(stderr),
            Err(error) => error,
        };
        attempt += 1;
        let Some(mut left) = retry_delay(&error, attempt) else {
            return Err(JobStatus::Failed(error.to_string()));
        };
        while !left.is_zero() {
            let in_seconds = left.as_secs_f64().ceil() as u64;
            update(Update::Status(JobStatus::Retrying {
                attempt,
                in_seconds,
            }));
            let tick = left.min(Duration::from_secs(1));
            // It ends early only for a pause, a cancel or a dropped sender, which `stopped` tells apart.
            let wait = control.wait_for(|control| *control != Control::Run);
            if tokio::time::timeout(tick, wait).await.is_ok() {
                break;
            }
            left -= tick;
        }
    }
}

fn stopped(control: &watch::Receiver<Control>) -> Option<JobStatus> {
    match *control.borrow() {
        Control::Pause => Some(JobStatus::Paused),
        Control::Cancel => Some(JobStatus::Cancelled),
        Control::Run => control
            .has_changed()
            .is_err()
            .then_some(JobStatus::Cancelled),
    }
}

/// Takes what `new` knows and keeps the rest.
fn merge(media: &mut MediaMetadata, mut new: MediaMetadata) {
    let old = std::mem::take(media);
    if old.site == spotify::SITE {
        new.title = None;
        new.artist = None;
        new.thumbnail = None;
        new.site.clear();
    }
    let text = |new: String, old| if new.is_empty() { old } else { new };
    *media = MediaMetadata {
        id: text(new.id, old.id),
        url: text(new.url, old.url),
        title: new.title.or(old.title),
        artist: new.artist.or(old.artist),
        album: new.album.or(old.album),
        track: new.track.or(old.track),
        seconds: new.seconds.or(old.seconds),
        thumbnail: new.thumbnail.or(old.thumbnail),
        site: text(new.site, old.site),
        playlist: new.playlist.or(old.playlist),
    };
}

fn newest(folder: &Path, extension: &str) -> Option<PathBuf> {
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|found| found.eq_ignore_ascii_case(extension))
        })
        .filter_map(|path| Some((path.metadata().ok()?.modified().ok()?, path)))
        .max()
        .map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FormatPreset, Quality, SearchSite};
    use std::sync::Mutex;

    struct Fake<F>(F);

    impl<F: FnMut(&mut (dyn FnMut(Line) + Send)) -> Result<Exit> + Send> Step for Fake<F> {
        async fn run(
            &mut self,
            _: &mut watch::Receiver<Control>,
            on_line: &mut (dyn FnMut(Line) + Send),
        ) -> Result<Exit> {
            (self.0)(on_line)
        }
    }

    fn fake<F: FnMut(&mut (dyn FnMut(Line) + Send)) -> Result<Exit> + Send>(run: F) -> Fake<F> {
        Fake(run)
    }

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("sona-runner-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn request() -> JobRequest {
        JobRequest {
            media: MediaMetadata {
                url: "https://example.com/song".into(),
                title: Some("Old title".into()),
                album: Some("Album".into()),
                playlist: Some("Mix".into()),
                ..Default::default()
            },
            format: FormatPreset::Mp3,
            quality: Quality::Best,
        }
    }

    #[test]
    fn spotify_names_outlast_youtubes() {
        let media = |site: &str, text: &str| MediaMetadata {
            url: text.into(),
            title: Some(text.into()),
            artist: Some(text.into()),
            thumbnail: Some(text.into()),
            site: site.into(),
            ..Default::default()
        };
        let mut merged = media("Spotify", "old");
        merge(&mut merged, media("Youtube", "new"));
        let expected = MediaMetadata {
            url: "new".into(),
            ..media("Spotify", "old")
        };
        assert_eq!(merged, expected);
    }

    fn progress(downloaded: u64) -> Progress {
        Progress {
            downloaded,
            ..Default::default()
        }
    }

    fn offline() -> Error {
        Error::Network("timed out".into())
    }

    fn quick(error: &Error, attempt: u32) -> Option<Duration> {
        (error.is_temporary() && attempt <= 2).then_some(Duration::from_millis(5))
    }

    fn slow(_: &Error, _: u32) -> Option<Duration> {
        Some(Duration::from_secs(60))
    }

    #[derive(Default)]
    struct Seen(Mutex<Vec<Update>>);

    impl Seen {
        fn push(&self, update: Update) {
            self.0.lock().unwrap().push(update);
        }

        fn statuses(&self) -> Vec<JobStatus> {
            let seen = self.0.lock().unwrap();
            seen.iter()
                .filter_map(|update| match update {
                    Update::Status(status) => Some(status.clone()),
                    Update::Metadata(_) => None,
                })
                .collect()
        }
    }

    #[tokio::test]
    async fn success_reports_progress_and_the_freshest_metadata() {
        let work = Folder::new("success");
        let (_sender, control) = watch::channel(Control::Run);
        let seen = Seen::default();
        let report = |update| seen.push(update);
        let result = fetch(
            &request(),
            &work.0,
            control,
            &report,
            quick,
            fake(|on_line| {
                on_line(Line::Metadata(MediaMetadata {
                    title: Some("New title".into()),
                    ..Default::default()
                }));
                for downloaded in 1..=50 {
                    on_line(Line::Progress(progress(downloaded)));
                }
                on_line(Line::Downloaded);
                on_line(Line::File("song.mp3".into()));
                Ok(Exit::Success)
            }),
        )
        .await;

        let (file, media) = result.unwrap();
        assert_eq!(file, work.0.join("song.mp3"));
        assert_eq!(media.url, "https://example.com/song");
        assert_eq!(media.title.as_deref(), Some("New title"));
        assert_eq!(media.album.as_deref(), Some("Album"));
        assert_eq!(media.playlist.as_deref(), Some("Mix"));
        let statuses = seen.statuses();
        assert_eq!(statuses[0], JobStatus::Downloading(Progress::default()));
        assert_eq!(statuses[1], JobStatus::Downloading(progress(1)));
        assert!(statuses.len() < 10, "{} updates", statuses.len());
        assert_eq!(
            statuses[statuses.len() - 2..],
            [JobStatus::Downloading(progress(50)), JobStatus::Converting]
        );
        assert!(
            seen.0
                .lock()
                .unwrap()
                .iter()
                .any(|update| matches!(update, Update::Metadata(sent) if *sent == media))
        );
    }

    #[tokio::test]
    async fn a_missing_file_line_falls_back_to_the_newest_match() {
        let work = Folder::new("fallback");
        let (_sender, control) = watch::channel(Control::Run);
        let result = fetch(
            &request(),
            &work.0,
            control,
            &|_| {},
            quick,
            fake(|_| {
                let now = std::time::SystemTime::now();
                for (name, age) in [("a.mp3", 0), ("b.mp3", 60), ("cover.jpg", 0)] {
                    let file = std::fs::File::create(work.0.join(name)).unwrap();
                    file.set_modified(now - Duration::from_secs(age)).unwrap();
                }
                Ok(Exit::Success)
            }),
        )
        .await;
        assert_eq!(result.unwrap().0, work.0.join("a.mp3"));
    }

    #[tokio::test]
    async fn success_without_any_file_fails() {
        let work = Folder::new("nothing");
        let (_sender, control) = watch::channel(Control::Run);
        let result = fetch(
            &request(),
            &work.0,
            control,
            &|_| {},
            quick,
            fake(|_| Ok(Exit::Success)),
        )
        .await;
        assert!(matches!(result, Err(JobStatus::Failed(_))));
    }

    #[tokio::test]
    async fn a_temporary_error_is_retried() {
        let work = Folder::new("retry");
        let (_sender, control) = watch::channel(Control::Run);
        let seen = Seen::default();
        let report = |update| seen.push(update);
        let mut runs = 0;
        let result = fetch(
            &request(),
            &work.0,
            control,
            &report,
            quick,
            fake(|on_line| {
                runs += 1;
                if runs == 1 {
                    return Err(offline());
                }
                on_line(Line::File("song.mp3".into()));
                Ok(Exit::Success)
            }),
        )
        .await;
        assert!(result.is_ok());
        let downloading = JobStatus::Downloading(Progress::default());
        assert_eq!(
            seen.statuses(),
            [
                downloading.clone(),
                JobStatus::Retrying {
                    attempt: 1,
                    in_seconds: 1
                },
                downloading
            ]
        );
    }

    #[tokio::test]
    async fn gives_up_with_the_last_error() {
        let work = Folder::new("give-up");
        for (error, expected_runs) in [(offline(), 3), (Error::Source("Private video".into()), 1)] {
            let (_sender, control) = watch::channel(Control::Run);
            let mut runs = 0;
            let result = fetch(
                &request(),
                &work.0,
                control,
                &|_| {},
                quick,
                fake(|_| {
                    runs += 1;
                    Err(error.clone())
                }),
            )
            .await;
            assert_eq!(result, Err(JobStatus::Failed(error.to_string())));
            assert_eq!(runs, expected_runs);
        }
    }

    #[tokio::test]
    async fn stopping_mid_download_ends_the_job() {
        let work = Folder::new("stop");
        for (asked, expected) in [
            (Control::Pause, JobStatus::Paused),
            (Control::Cancel, JobStatus::Cancelled),
        ] {
            let (sender, control) = watch::channel(Control::Run);
            let seen = Seen::default();
            let report = |update| seen.push(update);
            let result = fetch(
                &request(),
                &work.0,
                control,
                &report,
                quick,
                fake(|on_line| {
                    on_line(Line::Progress(progress(1)));
                    on_line(Line::Progress(progress(2)));
                    sender.send(asked).unwrap();
                    Ok(Exit::Stopped(asked))
                }),
            )
            .await;
            assert_eq!(result, Err(expected));
            assert_eq!(
                seen.statuses().last(),
                Some(&JobStatus::Downloading(progress(2)))
            );
        }
    }

    #[tokio::test]
    async fn a_retry_wait_counts_down_and_stops_at_once() {
        let work = Folder::new("wait");
        for (asked, expected) in [
            (Some(Control::Pause), JobStatus::Paused),
            (Some(Control::Cancel), JobStatus::Cancelled),
            (None, JobStatus::Cancelled),
        ] {
            let (sender, control) = watch::channel(Control::Run);
            let sender = Mutex::new(Some(sender));
            let seen = Seen::default();
            let started = Instant::now();
            let report = |update| {
                if matches!(
                    update,
                    Update::Status(JobStatus::Retrying { in_seconds: 59, .. })
                ) {
                    let sender = sender.lock().unwrap().take().unwrap();
                    if let Some(asked) = asked {
                        sender.send(asked).unwrap();
                    }
                }
                seen.push(update);
            };
            let result = fetch(
                &request(),
                &work.0,
                control,
                &report,
                slow,
                fake(|_| Err(offline())),
            )
            .await;
            assert_eq!(result, Err(expected));
            assert!(started.elapsed() < Duration::from_secs(10));
            assert_eq!(
                seen.statuses()[1..],
                [
                    JobStatus::Retrying {
                        attempt: 1,
                        in_seconds: 60
                    },
                    JobStatus::Retrying {
                        attempt: 1,
                        in_seconds: 59
                    }
                ]
            );
        }
    }

    #[tokio::test]
    async fn only_a_pause_keeps_the_work_folder() {
        fn sendable<T: Send>(future: T) -> T {
            future
        }
        let root = Folder::new("clean");
        let config = Config {
            output_dir: root.0.join("out"),
            template: "{title}.{ext}".into(),
            format: FormatPreset::Mp3,
            quality: Quality::Best,
            search_site: SearchSite::YouTube,
            max_downloads: 1,
            proxy: String::new(),
            ytdlp_path: None,
            ffmpeg_path: None,
        };
        let tools = ToolPaths {
            ytdlp: "yt-dlp".into(),
            ffmpeg: None,
        };
        let work = root.0.join("work");
        for (asked, expected) in [
            (Control::Pause, JobStatus::Paused),
            (Control::Cancel, JobStatus::Cancelled),
        ] {
            let (_sender, control) = watch::channel(asked);
            let request = request();
            let status = sendable(run(&request, &tools, &config, &work, control, &|_| {})).await;
            assert_eq!(status, expected);
            assert_eq!(work.exists(), status == JobStatus::Paused);
        }
    }
}
