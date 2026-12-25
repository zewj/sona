//! Named states for headless checks: `sona --snap out.png --scene active`.

use crate::state::Search;
use crate::{Screen, Ui};
use rune::TextEdit;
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
    ("history", history),
    ("history-empty", history_empty),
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
        url: format!("https://example.com/sample-{n}"),
        title: Some(format!("Sample song {n}")),
        artist: Some("Sample artist".into()),
        album: Some("Sample album".into()),
        track: u32::try_from(n).ok(),
        seconds: Some(180.0 + n as f64),
        thumbnail: None,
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
                name.starts_with("history"),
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
