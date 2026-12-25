//! Named states for headless checks: `sona --snap out.png --scene active`.

use crate::state::Search;
use crate::{Screen, Ui};
use rune::{Pixels, TextEdit};
use sona_core::{
    Config, DownloadJob, FormatPreset, HistoryEntry, JobId, JobRequest, JobStatus, MediaMetadata,
    Progress, Quality, SearchSite, ToolStatus,
};

type Scene = (&'static str, fn(&mut Ui));

pub const SCENES: &[Scene] = &[
    ("empty", empty),
    ("active", active),
    ("long-titles", long_titles),
    ("search", search),
    ("no-results", no_results),
    ("problem", problem),
    ("installing", installing),
    ("tools-failed", tools_failed),
    ("missing-ffmpeg", missing_ffmpeg),
    ("history", history),
    ("history-empty", history_empty),
    ("library-grid", library_grid),
    ("playlists", playlists),
    ("playlists-empty", playlists_empty),
    ("typed-link", typed_link),
    ("typed-words", typed_words),
    ("folded", folded),
    ("toast", toast),
    ("settings", settings),
    ("settings-error", settings_error),
];

fn empty(s: &mut Ui) {
    s.screen = Screen::Queue;
    s.jobs.clear();
    s.history.clear();
    s.search = None;
    s.problem = None;
    s.resolving = false;
    s.input = TextEdit::default();
    s.sidebar_folded = false;
    s.grid = false;
    s.open_playlist = None;
    s.toast = None;
    s.covers.samples = (1..=12)
        .filter(|n| n % 4 != 0)
        .map(|n| (thumbnail(n), sample_cover(n)))
        .collect();
    s.tools = ToolStatus::Ready {
        ytdlp: "2026.01.01".into(),
        ffmpeg: "8.0".into(),
        warning: None,
    };
}

fn active(s: &mut Ui) {
    empty(s);
    let statuses = [
        downloading(),
        JobStatus::Converting,
        JobStatus::Retrying {
            attempt: 2,
            in_seconds: 8,
        },
        JobStatus::Waiting,
        JobStatus::Paused,
        JobStatus::Failed(
            "The site is limiting downloads. Wait a few minutes, then try again.".into(),
        ),
        JobStatus::Cancelled,
        JobStatus::Done("Sample folder/Sample song 8.m4a".into()),
    ];
    s.jobs = (1..)
        .zip(statuses)
        .map(|(id, status)| job(id, media(id), status))
        .collect();
}

fn long_titles(s: &mut Ui) {
    empty(s);
    let titles = [
        "SampleSongWithoutAnySpaces".repeat(8),
        "Sample song with a very long title that keeps going ".repeat(4),
        "とても長いタイトルのサンプル曲".repeat(6),
        "아주 긴 제목의 샘플 노래 ".repeat(8),
    ];
    let statuses = [
        downloading(),
        JobStatus::Paused,
        JobStatus::Failed(
            "Sample error that is long enough to need more than one line. ".repeat(3),
        ),
        JobStatus::Done("Sample folder/Sample song.m4a".into()),
    ];
    s.jobs = (1..)
        .zip(titles)
        .zip(statuses)
        .map(|((id, title), status)| {
            let artist = Some("Sample artist with a very long name ".repeat(4));
            job(
                id,
                MediaMetadata {
                    title: Some(title),
                    artist,
                    ..media(id)
                },
                status,
            )
        })
        .collect();
}

fn search(s: &mut Ui) {
    empty(s);
    s.jobs = vec![job(1, media(1), downloading())];
    s.search = Some(Search {
        query: "sample song".into(),
        results: (2..=11).map(media).collect(),
    });
}

fn no_results(s: &mut Ui) {
    empty(s);
    s.search = Some(Search {
        query: "sample search with no matches".into(),
        results: Vec::new(),
    });
}

fn problem(s: &mut Ui) {
    empty(s);
    s.jobs = vec![job(1, media(1), JobStatus::Paused)];
    s.problem = Some("Couldn't connect. Check your internet connection. (sample error)".into());
}

fn installing(s: &mut Ui) {
    empty(s);
    s.tools = ToolStatus::Working("Downloading ffmpeg".into());
}

fn tools_failed(s: &mut Ui) {
    empty(s);
    s.tools = ToolStatus::Failed(
        "Couldn't download yt-dlp. Check your internet connection, then try again.".into(),
    );
}

fn missing_ffmpeg(s: &mut Ui) {
    active(s);
    s.tools = ToolStatus::Failed(
        "ffmpeg is missing and couldn't be downloaded. Check your internet connection, then try again."
            .into(),
    );
}

fn library_grid(s: &mut Ui) {
    history(s);
    s.grid = true;
}

fn playlists(s: &mut Ui) {
    history(s);
    s.screen = Screen::Playlists;
    for (i, entry) in s.history.iter_mut().enumerate() {
        let name = ["Sample playlist", "Sample album"].get(i / 4);
        entry.request.media.playlist = name.map(|name| (*name).into());
    }
    s.jobs = vec![
        job(20, media(20), downloading()),
        job(21, media(21), JobStatus::Failed("Sample error.".into())),
    ];
    for job in &mut s.jobs {
        job.request.media.playlist = Some("Sample playlist".into());
    }
    s.open_playlist = Some("Sample playlist".into());
}

fn playlists_empty(s: &mut Ui) {
    empty(s);
    s.screen = Screen::Playlists;
}

fn typed_link(s: &mut Ui) {
    empty(s);
    s.input = TextEdit::new("https://soundcloud.com/sample-artist/sample-song");
}

fn typed_words(s: &mut Ui) {
    empty(s);
    s.input = TextEdit::new("sample song");
}

fn folded(s: &mut Ui) {
    active(s);
    s.sidebar_folded = true;
}

fn toast(s: &mut Ui) {
    history(s);
    s.toast = Some(("Added to the queue".into(), f64::INFINITY));
}

fn thumbnail(n: JobId) -> String {
    format!("https://example.com/sample-{n}.jpg")
}

/// A plain drawing, so that no real artwork is shipped.
fn sample_cover(n: JobId) -> Pixels {
    const SIZE: u32 = 64;
    let tones = [[52, 58, 74], [94, 74, 62], [58, 82, 78], [84, 66, 88]];
    let tone: [u32; 3] = tones[n as usize % tones.len()];
    let ring = 14 + (n as i32 % 4) * 4;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (dx, dy) = (x as i32 - 32, y as i32 - 32);
            let lit = if dx * dx + dy * dy < ring * ring {
                60
            } else {
                y / 2
            };
            rgba.extend(tone.map(|c| (c + lit) as u8));
            rgba.push(255);
        }
    }
    Pixels::from_rgba(SIZE, SIZE, rgba)
}

fn history(s: &mut Ui) {
    history_empty(s);
    s.history = (1..=12)
        .map(|id| HistoryEntry {
            id,
            request: request(media(id)),
            path: format!("Sample folder/Sample song {id}.m4a").into(),
            finished_at: 1_767_225_600 - id * 40_000,
            missing: id == 2,
        })
        .collect();
}

fn history_empty(s: &mut Ui) {
    empty(s);
    s.screen = Screen::History;
    s.history_search = TextEdit::default();
}

fn settings(s: &mut Ui) {
    empty(s);
    s.screen = Screen::Settings;
    s.draft = sample_config();
    s.draft_folder = TextEdit::new("Sample folder/Music");
    s.draft_template = TextEdit::new(sona_core::config::DEFAULT_TEMPLATE);
    s.draft_proxy = TextEdit::default();
    s.draft_error = None;
}

fn settings_error(s: &mut Ui) {
    settings(s);
    s.draft_proxy = TextEdit::new("sample proxy");
    s.draft_error = Some("The proxy needs a full address, such as socks5://127.0.0.1:1080.".into());
}

fn sample_config() -> Config {
    Config {
        output_dir: "Sample folder/Music".into(),
        template: sona_core::config::DEFAULT_TEMPLATE.into(),
        format: FormatPreset::M4a,
        quality: Quality::Best,
        search_site: SearchSite::YouTube,
        max_downloads: 3,
        proxy: String::new(),
        ytdlp_path: None,
        ffmpeg_path: None,
    }
}

fn downloading() -> JobStatus {
    JobStatus::Downloading(Progress {
        fraction: Some(0.42),
        downloaded: 4_200_000,
        total: Some(10_000_000),
        bytes_per_second: Some(1_250_000.0),
        eta_seconds: Some(5),
    })
}

fn media(n: JobId) -> MediaMetadata {
    MediaMetadata {
        id: format!("sample-{n}"),
        url: match n % 3 {
            0 => format!("https://soundcloud.com/sample/{n}"),
            1 => format!("https://www.youtube.com/watch?v=sample{n}"),
            _ => format!("https://sample.bandcamp.com/track/{n}"),
        },
        title: Some(format!("Sample song {n}")),
        artist: Some("Sample artist".into()),
        album: Some("Sample album".into()),
        track: u32::try_from(n).ok(),
        seconds: Some(180.0 + n as f64),
        thumbnail: Some(thumbnail(n)),
        playlist: None,
        site: "YouTube".into(),
    }
}

fn request(media: MediaMetadata) -> JobRequest {
    JobRequest {
        media,
        format: FormatPreset::M4a,
        quality: Quality::Best,
    }
}

fn job(id: JobId, media: MediaMetadata, status: JobStatus) -> DownloadJob {
    DownloadJob {
        id,
        request: request(media),
        status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenes_do_not_leak_into_each_other() {
        // A scene can be opened after another one in Rune's playground.
        let mut s = Ui::new(sample_config(), |_| {});
        for (name, fill) in SCENES {
            fill(&mut s);
            assert_eq!(
                s.screen == Screen::History,
                matches!(
                    *name,
                    "history" | "history-empty" | "library-grid" | "toast"
                ),
                "{name}"
            );
            assert_eq!(
                s.screen == Screen::Settings,
                name.starts_with("settings"),
                "{name}"
            );
            assert_eq!(s.problem.is_some(), *name == "problem", "{name}");
            assert_eq!(
                s.search.is_some(),
                matches!(*name, "search" | "no-results"),
                "{name}"
            );
        }
    }

    #[test]
    fn active_shows_every_status_once() {
        let mut s = Ui::new(sample_config(), |_| {});
        active(&mut s);
        let kinds: std::collections::HashSet<_> = s
            .jobs
            .iter()
            .map(|job| std::mem::discriminant(&job.status))
            .collect();
        assert_eq!((s.jobs.len(), kinds.len()), (8, 8));
    }
}
