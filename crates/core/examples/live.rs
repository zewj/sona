//! Runs the real engine against real sites: `cargo run -p sona-core --example live -- <empty folder>`.
//! Needs internet, and downloads yt-dlp and ffmpeg into the folder the first time.

use sona_core::config::Paths;
use sona_core::{
    Command, Config, Engine, FormatPreset, JobId, JobStatus, MediaMetadata, Quality, QueueEvent,
    SearchSite, ToolStatus,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::error::TryRecvError;

const SOUNDCLOUD: &str = "https://soundcloud.com/user-923503254/skate-destroy";
const YOUTUBE: &str = "https://www.youtube.com/watch?v=jNQXAC9IVRw";
const PLAYLIST: &str = "https://soundcloud.com/the-concept-band/sets/the-royal-concept-ep";
const DEAD: &str = "https://www.youtube.com/watch?v=aaaaaaaaaaa";
const LARGE: &str = "https://www.youtube.com/watch?v=aqz-KE-bpKQ";
const SPOTIFY: &str = "https://open.spotify.com/track/1VsTvfmPwrJxIP5idldxX7";

struct Session {
    engine: Engine,
    events: UnboundedReceiver<QueueEvent>,
    started: Instant,
    jobs: BTreeMap<JobId, (String, JobStatus)>,
    results: Option<usize>,
    history: usize,
    ready: bool,
    problems: Vec<String>,
    /// Covers named by events, and whether they arrived.
    covers: BTreeMap<String, bool>,
}

impl Session {
    fn open(root: &Path) -> Self {
        let (engine, events) = Engine::start(Paths::in_folder(root)).expect("the engine starts");
        Self {
            engine,
            events,
            started: Instant::now(),
            jobs: BTreeMap::new(),
            results: None,
            history: 0,
            ready: false,
            problems: Vec::new(),
            covers: BTreeMap::new(),
        }
    }

    fn submit(&self, text: &str, format: FormatPreset, quality: Quality) {
        self.engine.send(Command::Submit {
            text: text.into(),
            format,
            quality,
            site: SearchSite::YouTube,
        });
    }

    fn wants(&mut self, media: &MediaMetadata) {
        if let Some(url) = &media.thumbnail {
            self.covers.entry(url.clone()).or_default();
        }
    }

    fn note(&mut self, event: QueueEvent) {
        let at = self.started.elapsed().as_secs_f32();
        match event {
            QueueEvent::Added(job) => {
                let media = &job.request.media;
                self.wants(media);
                println!(
                    "{at:6.1}s added {} {} from {:?}",
                    job.id, media.url, media.playlist
                );
                self.jobs
                    .insert(job.id, (job.request.media.url, job.status));
            }
            QueueEvent::Status(id, status) => {
                let quiet = matches!(status, JobStatus::Downloading(_))
                    && matches!(self.jobs[&id].1, JobStatus::Downloading(_));
                if !quiet {
                    println!("{at:6.1}s job {id}: {status:?}");
                }
                self.jobs.get_mut(&id).unwrap().1 = status;
            }
            QueueEvent::Metadata(id, media) => {
                self.wants(&media);
                println!(
                    "{at:6.1}s job {id} is {:?} by {:?} from {:?}",
                    media.title, media.artist, media.playlist
                );
            }
            QueueEvent::Tools(status) => {
                println!("{at:6.1}s tools {status:?}");
                self.ready = matches!(status, ToolStatus::Ready { .. });
                assert!(!matches!(status, ToolStatus::Failed(_)));
            }
            QueueEvent::SearchResults { query, results } => {
                println!("{at:6.1}s {} results for {query:?}", results.len());
                self.results = Some(results.len());
                results.iter().for_each(|media| self.wants(media));
            }
            QueueEvent::History(entries) => {
                self.history = entries.len();
                entries.iter().for_each(|e| self.wants(&e.request.media));
            }
            QueueEvent::Art { url, path } => {
                let size = path.metadata().expect("the cover is on disk").len();
                println!("{at:6.1}s cover {size} bytes {} for {url}", path.display());
                let before = self.covers.insert(url, true);
                assert_eq!(before, Some(false), "a cover comes once, after its item");
            }
            QueueEvent::Problem(text) => {
                println!("{at:6.1}s problem: {text}");
                self.problems.push(text);
            }
            QueueEvent::Removed(id) => {
                self.jobs.remove(&id);
            }
            QueueEvent::Resolving(_) | QueueEvent::ConfigSaved(_) => {}
        }
    }

    fn until(&mut self, what: &str, seconds: u64, done: impl Fn(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(seconds);
        while !done(self) {
            assert!(Instant::now() < end, "timed out waiting for: {what}");
            match self.events.try_recv() {
                Ok(event) => self.note(event),
                Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(20)),
                Err(TryRecvError::Disconnected) => panic!("the engine stopped during: {what}"),
            }
        }
        println!("{:6.1}s OK {what}", self.started.elapsed().as_secs_f32());
    }

    fn job(&self, url: &str) -> Option<(JobId, &JobStatus)> {
        self.jobs
            .iter()
            .rev()
            .find(|(_, (job, _))| job == url)
            .map(|(id, (_, status))| (*id, status))
    }

    fn downloaded(&self, id: JobId) -> u64 {
        match &self.jobs[&id].1 {
            JobStatus::Downloading(p) => p.downloaded,
            _ => 0,
        }
    }
}

fn main() {
    let root = PathBuf::from(std::env::args().nth(1).expect("a folder to work in"));
    let out = root.join("music");
    std::fs::create_dir_all(&out).unwrap();
    let config = Config {
        output_dir: out,
        max_downloads: 4,
        ..Config::default()
    };
    config.save(&Paths::in_folder(&root).config).unwrap();

    let mut s = Session::open(&root);
    s.until("tools are ready", 180, |s| s.ready);

    s.submit(SOUNDCLOUD, FormatPreset::M4a, Quality::Best);
    s.submit(SOUNDCLOUD, FormatPreset::Mp3, Quality::Kbps192);
    s.submit(YOUTUBE, FormatPreset::Opus, Quality::Best);
    s.submit(YOUTUBE, FormatPreset::Flac, Quality::Best);
    s.submit(YOUTUBE, FormatPreset::Wav, Quality::Best);
    s.submit(YOUTUBE, FormatPreset::Video, Quality::Best);
    s.submit(PLAYLIST, FormatPreset::M4a, Quality::Best);
    s.submit(SPOTIFY, FormatPreset::Mp3, Quality::Best);
    s.submit(DEAD, FormatPreset::M4a, Quality::Best);
    s.submit("me at the zoo", FormatPreset::M4a, Quality::Best);
    s.until("search results", 60, |s| s.results.is_some());
    s.until("every job ended", 150, |s| {
        s.jobs.len() >= 12
            && !s.problems.is_empty()
            && s.jobs.values().all(|(_, status)| status.is_finished())
    });
    assert!(s.results > Some(0));
    s.until("every cover arrived", 30, |s| {
        s.covers.values().all(|here| *here)
    });
    let saved = s
        .jobs
        .values()
        .filter(|(_, status)| matches!(status, JobStatus::Done(path) if path.is_file()))
        .count();
    println!("       {saved} files saved, problems: {:?}", s.problems);

    s.submit(LARGE, FormatPreset::Video, Quality::Best);
    s.until("the large download is moving", 60, |s| {
        s.job(LARGE)
            .is_some_and(|(id, _)| s.downloaded(id) > 30_000_000)
    });
    let (id, _) = s.job(LARGE).unwrap();
    let before = s.downloaded(id);
    s.engine.send(Command::Pause(id));
    s.until("paused", 10, |s| s.jobs[&id].1 == JobStatus::Paused);
    s.engine.send(Command::Resume(id));
    s.until("resumed", 40, |s| s.downloaded(id) > 0);
    let after = s.downloaded(id);
    println!("       paused at {before} bytes, first report after resuming {after}");
    assert!(after >= before, "the download started over");

    let quitting = Instant::now();
    s.engine.shutdown();
    println!("       quit in {:.1}s", quitting.elapsed().as_secs_f32());

    let mut s = Session::open(&root);
    s.until("reopened with the large job paused", 60, |s| {
        s.ready && s.job(LARGE).is_some_and(|(_, st)| *st == JobStatus::Paused)
    });
    s.engine.send(Command::Cancel(id));
    s.until("cancelled", 10, |s| s.jobs[&id].1 == JobStatus::Cancelled);
    assert_eq!(s.history, saved, "every saved file is in the history");
    s.engine.shutdown();
    println!("       all checks passed");
}
