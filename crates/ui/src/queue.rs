//! The download queue: what is running, what waits, and what went wrong.

use crate::Ui;
use crate::components::{
    TrackRow, cover, empty_state, icon_button, icons, progress_bar, scrolling, waveform,
};
use crate::root::show as show_screen;
use crate::source::Source;
use crate::theme::{Theme, theme};
use crate::{Screen, history};
use rune::{El, GrowthSpec, Icon, TextEdit, Tx, col, row, spacer, text};
use rune_kit::{Button, ButtonVariant, ControlSize};
use sona_core::{Command, DownloadJob, JobId, JobStatus, Progress};
use std::path::Path;
use std::rc::Rc;

/// Searches offered while the queue is empty.
const EXAMPLES: [&str; 2] = ["lofi piano", "live at KEXP"];

pub fn view(s: &Ui, t: &'static Theme, narrow: bool) -> El {
    let page = col().key("queue").w_full().grow(1.0).min_h(0.0);
    if s.jobs.is_empty() {
        return page.child(empty(t));
    }
    let order = Rc::new(order(&s.jobs));
    let keys = order.clone();
    let rows = col()
        .key("queue-rows")
        .role("list")
        .label("Queue")
        .w_full()
        .px(t.space.lg)
        .growth(GrowthSpec::default())
        .virtual_rows(
            order.len(),
            88.0,
            move |_: &Ui, i| format!("queue-job-{}", keys[i]).into(),
            move |s: &Ui, i| {
                let job = s.jobs.iter().find(|job| job.id == order[i]);
                // The gap belongs to the row, so it closes with it.
                col()
                    .w_full()
                    .pb(theme().space.sm)
                    .children(job.map(|job| job_row(s, job, theme(), narrow)))
            },
        );
    page.child(header(s, t, narrow))
        .child(scrolling(t, "queue-list", rows))
}

/// Running jobs, then the rest in the order they will run, then finished ones. Failures come
/// first among those, and otherwise the newest.
fn order(jobs: &[DownloadJob]) -> Vec<JobId> {
    let ids = |test: fn(&JobStatus) -> bool| {
        let matching = jobs.iter().filter(move |job| test(&job.status));
        matching.map(|job| job.id)
    };
    ids(JobStatus::is_active)
        .chain(ids(|status| !status.is_active() && !status.is_finished()))
        .chain(ids(|status| matches!(status, JobStatus::Failed(_))).rev())
        .chain(ids(|status| matches!(status, JobStatus::Done(_) | JobStatus::Cancelled)).rev())
        .collect()
}

fn empty(t: &Theme) -> El {
    let mut examples = row()
        .gap(t.space.sm)
        .pt(t.space.md)
        .flex_wrap()
        .justify_center();
    for (i, words) in EXAMPLES.into_iter().enumerate() {
        examples = examples.child(
            example(format!("Search \u{201c}{words}\u{201d}"))
                .on_press(move |s: &mut Ui| {
                    s.input = TextEdit::new(words);
                    s.submit();
                })
                .build(&t.kit)
                .key(format!("queue-example-{i}")),
        );
    }
    let folder = example("Choose where to save".into())
        .on_press(|s: &mut Ui, tx: &mut Tx| {
            show_screen(s, Screen::Settings, tx);
            tx.focus_when_shown("settings-folder", true);
        })
        .build(&t.kit)
        .key("queue-example-folder");
    empty_state(
        t,
        "Drop a link here",
        "Or paste one above. Songs, albums and playlists work.",
        waveform(t),
    )
    .key("queue-empty")
    .child(examples.child(folder))
}

fn example(label: String) -> Button {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Large)
        .press_on_return(true)
}

fn header(s: &Ui, t: &Theme, narrow: bool) -> El {
    // Words need more room than a small window has.
    let button = |key: &str, label: &'static str, picture, act: fn(&mut Ui, &mut Tx)| {
        let button = if narrow {
            icon_button(t, picture, label, act).help(label)
        } else {
            Button::new(label)
                .variant(ButtonVariant::Ghost)
                .on_press(act)
                .build(&t.kit)
        };
        button.key(key.to_owned())
    };
    let any = |test: fn(&JobStatus) -> bool| s.jobs.iter().any(|job| test(&job.status));
    let mut line = row()
        .key("queue-header")
        .w_full()
        .h(52.0)
        .px(t.space.lg)
        .gap(t.space.xs)
        .center_y()
        .child(
            text(summary(&s.jobs))
                .key("queue-summary")
                .role("heading")
                .font(t.ty.number)
                .color(t.c.text_secondary)
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .child(spacer());
    if any(|status| matches!(status, JobStatus::Failed(_))) {
        line = line.child(button(
            "queue-retry-failed",
            "Retry failed",
            &icons::RETRY,
            |s, _| s.send(Command::RetryFailed),
        ));
    }
    // Both share a key, so keyboard focus survives the switch.
    if any(can_pause) {
        line = line.child(button(
            "queue-pause-all",
            "Pause all",
            &icons::PAUSE,
            |s, _| pause_all(s),
        ));
    } else if any(|status| *status == JobStatus::Paused) {
        line = line.child(button(
            "queue-pause-all",
            "Resume all",
            &icons::PLAY,
            |s, _| resume_all(s),
        ));
    }
    if any(JobStatus::is_finished) {
        line = line.child(button(
            "queue-clear-finished",
            "Clear done",
            &icons::CLEAR,
            |s, _| s.send(Command::ClearFinished),
        ));
    }
    line
}

fn can_pause(status: &JobStatus) -> bool {
    !status.is_finished() && *status != JobStatus::Paused
}

fn pause_all(s: &Ui) {
    // Waiting jobs go first, or each would start as soon as a running one stops.
    let (waiting, rest): (Vec<_>, Vec<_>) = s
        .jobs
        .iter()
        .filter(|job| can_pause(&job.status))
        .partition(|job| job.status == JobStatus::Waiting);
    for job in waiting.into_iter().chain(rest) {
        s.send(Command::Pause(job.id));
    }
}

fn resume_all(s: &Ui) {
    for job in s.jobs.iter().filter(|job| job.status == JobStatus::Paused) {
        s.send(Command::Resume(job.id));
    }
}

/// Such as "3 downloading · 14.2 MB/s total".
fn summary(jobs: &[DownloadJob]) -> String {
    let count = |test: fn(&JobStatus) -> bool| jobs.iter().filter(|job| test(&job.status)).count();
    let running = count(JobStatus::is_active);
    let waiting = count(|status| *status == JobStatus::Waiting);
    let paused = count(|status| *status == JobStatus::Paused);
    let failed = count(|status| matches!(status, JobStatus::Failed(_)));
    let speed: f64 = jobs
        .iter()
        .filter_map(|job| match &job.status {
            JobStatus::Downloading(progress) => progress.bytes_per_second,
            _ => None,
        })
        .sum();
    let mut parts = Vec::new();
    for (count, word) in [
        (running, "downloading"),
        (waiting, "waiting"),
        (paused, "paused"),
        (failed, "failed"),
    ] {
        if count > 0 {
            parts.push(format!("{count} {word}"));
        }
    }
    if speed > 0.0 {
        parts.insert(1, format!("{}/s total", size(speed as u64)));
    }
    if parts.is_empty() {
        "All done".into()
    } else {
        parts.join(" \u{b7} ")
    }
}

fn job_row(s: &Ui, job: &DownloadJob, t: &Theme, narrow: bool) -> El {
    let media = &job.request.media;
    let title = media.title.as_deref().unwrap_or(&media.url);
    let id = job.id;
    let failed = matches!(job.status, JobStatus::Failed(_));

    let numbers = text(status_line(&job.status))
        .key(format!("queue-status-{id}"))
        .font(t.ty.number)
        .color(if failed {
            t.c.danger
        } else {
            t.c.text_secondary
        });
    let buttons = actions(&job.status)
        .iter()
        .map(|&action| action_button(action, id, title, t))
        .collect();
    let mut line = TrackRow::new(
        cover(s, t, media, 48.0, !job.status.is_finished()),
        title,
        Source::of(&media.url),
    )
    .artist(media.artist.clone())
    .tag(history::format_name(&job.request))
    .numbers(numbers)
    .actions(buttons)
    .action_slots(2)
    .keep_actions(failed || job.status == JobStatus::Paused)
    .compact(narrow);
    match &job.status {
        JobStatus::Failed(message) => {
            line = line.note(
                text(message.as_str())
                    .key(format!("queue-error-{id}"))
                    .font(t.ty.small)
                    .color(t.c.danger)
                    .w_full()
                    .wrap(),
            );
        }
        JobStatus::Downloading(progress) => {
            line = line.bar(progress_bar(t, progress.fraction).key(format!("queue-progress-{id}")));
        }
        JobStatus::Converting => {
            line = line.bar(progress_bar(t, None).key(format!("queue-progress-{id}")));
        }
        _ => {}
    }
    line.build(t)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Action {
    Pause,
    Resume,
    Cancel,
    Show,
    Retry,
}

fn actions(status: &JobStatus) -> &'static [Action] {
    use Action::*;
    match status {
        JobStatus::Waiting => &[Cancel],
        JobStatus::Downloading(_) | JobStatus::Converting | JobStatus::Retrying { .. } => {
            &[Pause, Cancel]
        }
        JobStatus::Paused => &[Resume, Cancel],
        JobStatus::Done(_) => &[Show],
        JobStatus::Failed(_) | JobStatus::Cancelled => &[Retry],
    }
}

fn action_button(action: Action, id: JobId, title: &str, t: &Theme) -> El {
    // Pause and Resume share a key so keyboard focus survives the switch.
    let (label, key, picture): (_, _, &'static Icon) = match action {
        Action::Pause => ("Pause", "pause", &icons::PAUSE),
        Action::Resume => ("Resume", "pause", &icons::PLAY),
        Action::Cancel => ("Cancel", "cancel", &icons::CLOSE),
        Action::Show => ("Show in folder", "show", &icons::FOLDER),
        Action::Retry => ("Try again", "retry", &icons::RETRY),
    };
    icon_button(
        t,
        picture,
        format!("{label}: {title}"),
        move |s, _| match action {
            Action::Pause => s.send(Command::Pause(id)),
            Action::Resume => s.send(Command::Resume(id)),
            Action::Cancel => s.send(Command::Cancel(id)),
            Action::Retry => s.send(Command::Retry(id)),
            Action::Show => show(s, id),
        },
    )
    .key(format!("queue-{key}-{id}"))
    .help(label)
}

fn show(s: &mut Ui, id: JobId) {
    let Some(JobStatus::Done(path)) = s
        .jobs
        .iter()
        .find(|job| job.id == id)
        .map(|job| &job.status)
    else {
        return;
    };
    show_file(s, &path.clone());
}

pub fn show_file(s: &mut Ui, path: &Path) {
    if path.exists() {
        reveal(path);
    } else {
        s.problem = Some(format!(
            "{} is no longer in its folder. It may have been moved or deleted.",
            file_name(path)
        ));
    }
}

/// Shows the file in the system's file manager.
pub fn reveal(path: &Path) {
    let mut command = reveal_command(path);
    // Waiting off the UI thread keeps finished processes from piling up on Unix.
    std::thread::spawn(move || command.status());
}

#[cfg(windows)]
fn reveal_command(path: &Path) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    // Explorer ignores the file unless every separator is a backslash.
    let path: std::path::PathBuf = path.components().collect();
    let mut argument = std::ffi::OsString::from("/select,\"");
    argument.push(path);
    argument.push("\"");
    let mut command = std::process::Command::new("explorer.exe");
    command.raw_arg(argument);
    command
}

#[cfg(target_os = "macos")]
fn reveal_command(path: &Path) -> std::process::Command {
    let mut command = std::process::Command::new("open");
    command.arg("-R").arg(path);
    command
}

#[cfg(not(any(windows, target_os = "macos")))]
fn reveal_command(path: &Path) -> std::process::Command {
    let mut command = std::process::Command::new("xdg-open");
    command.arg(path.parent().unwrap_or(path));
    command
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn status_line(status: &JobStatus) -> String {
    match status {
        JobStatus::Waiting => "Waiting".into(),
        JobStatus::Downloading(progress) => progress_line(progress),
        JobStatus::Converting => "Converting".into(),
        JobStatus::Retrying { in_seconds, .. } => format!("Retry in {}", duration(*in_seconds)),
        JobStatus::Paused => "Paused".into(),
        JobStatus::Done(_) => "Saved".into(),
        JobStatus::Failed(_) => "Failed".into(),
        JobStatus::Cancelled => "Cancelled".into(),
    }
}

/// Percentage, speed and time left, with only what is known.
fn progress_line(p: &Progress) -> String {
    let mut parts = Vec::new();
    match p.fraction {
        Some(fraction) => parts.push(format!("{:.0}%", fraction.clamp(0.0, 1.0) * 100.0)),
        None if p.downloaded > 0 => parts.push(size(p.downloaded)),
        None => {}
    }
    if let Some(speed) = p.bytes_per_second {
        parts.push(format!("{}/s", size(speed as u64)));
    }
    if let Some(seconds) = p.eta_seconds {
        parts.push(duration(seconds));
    }
    if parts.is_empty() {
        "Starting".into()
    } else {
        parts.join(" \u{b7} ")
    }
}

/// Each limit sits just below the next unit, so rounding never gives "1000 KB".
fn size(bytes: u64) -> String {
    let n = bytes as f64;
    match bytes {
        0..1_000 => format!("{bytes} B"),
        1_000..999_500 => format!("{:.0} KB", n / 1e3),
        999_500..999_950_000 => format!("{:.1} MB", n / 1e6),
        _ => format!("{:.1} GB", n / 1e9),
    }
}

/// `m:ss` or `h:mm:ss`.
pub fn duration(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime};
    use sona_core::{Config, FormatPreset, JobRequest, MediaMetadata, Quality, SearchSite};
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::Rc;

    type Sent = Rc<RefCell<Vec<Command>>>;

    fn job(id: JobId, status: JobStatus) -> DownloadJob {
        DownloadJob {
            id,
            request: JobRequest {
                media: MediaMetadata {
                    url: format!("https://example.com/{id}"),
                    title: Some(format!("Song {id}")),
                    artist: Some("Someone".into()),
                    ..Default::default()
                },
                format: FormatPreset::Mp3,
                quality: Quality::Best,
            },
            status,
        }
    }

    fn page(s: &Ui, _: &mut Cx<Ui>) -> El {
        col()
            .w_full()
            .h_full()
            .fill(theme().c.canvas)
            .child(view(s, theme(), true))
    }

    fn window(jobs: Vec<DownloadJob>) -> (Runtime<Ui>, Sent) {
        let sent = Sent::default();
        let log = sent.clone();
        let config = Config {
            output_dir: PathBuf::new(),
            template: String::new(),
            format: FormatPreset::Mp3,
            quality: Quality::Best,
            search_site: SearchSite::YouTube,
            max_downloads: 1,
            proxy: String::new(),
            ytdlp_path: None,
            ffmpeg_path: None,
        };
        let mut ui = Ui::new(config, move |command| log.borrow_mut().push(command));
        ui.jobs = jobs;
        let mut rt = Runtime::new(ui, page, (480.0, 420.0), Env::new(true, 1.0));
        for _ in 0..5 {
            rt.frame(1.0 / 60.0);
        }
        (rt, sent)
    }

    fn rect(rt: &Runtime<Ui>, key: &str) -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .expect(key)
            .rect
    }

    fn progress() -> Progress {
        Progress {
            fraction: Some(0.42),
            downloaded: 3_100_000,
            total: Some(7_400_000),
            bytes_per_second: Some(1_200_000.0),
            eta_seconds: Some(4),
        }
    }

    fn every_status() -> [JobStatus; 8] {
        [
            JobStatus::Waiting,
            JobStatus::Downloading(progress()),
            JobStatus::Converting,
            JobStatus::Retrying {
                attempt: 2,
                in_seconds: 12,
            },
            JobStatus::Paused,
            JobStatus::Done("music/missing.mp3".into()),
            JobStatus::Failed("The site said no.".into()),
            JobStatus::Cancelled,
        ]
    }

    #[test]
    fn sizes_change_unit_without_rounding_up_to_a_thousand() {
        let cases = [
            (0, "0 B"),
            (999, "999 B"),
            (1_000, "1 KB"),
            (999_499, "999 KB"),
            (999_500, "1.0 MB"),
            (7_400_000, "7.4 MB"),
            (999_949_999, "999.9 MB"),
            (999_950_000, "1.0 GB"),
            (2_500_000_000, "2.5 GB"),
        ];
        for (bytes, words) in cases {
            assert_eq!(size(bytes), words);
        }
    }

    #[test]
    fn durations_read_like_a_player() {
        for (seconds, words) in [(0, "0:00"), (59, "0:59"), (71, "1:11"), (3_720, "1:02:00")] {
            assert_eq!(duration(seconds), words);
        }
    }

    #[test]
    fn progress_shows_only_what_is_known() {
        assert_eq!(
            progress_line(&progress()),
            "42% \u{b7} 1.2 MB/s \u{b7} 0:04"
        );
        assert_eq!(progress_line(&Progress::default()), "Starting");
        let unknown_size = Progress {
            downloaded: 3_100_000,
            bytes_per_second: Some(80_000.0),
            ..Default::default()
        };
        assert_eq!(progress_line(&unknown_size), "3.1 MB \u{b7} 80 KB/s");
    }

    #[test]
    fn every_status_has_its_words_and_buttons() {
        use Action::*;
        let expected: [(&str, &[Action]); 8] = [
            ("Waiting", &[Cancel]),
            ("42% \u{b7} 1.2 MB/s \u{b7} 0:04", &[Pause, Cancel]),
            ("Converting", &[Pause, Cancel]),
            ("Retry in 0:12", &[Pause, Cancel]),
            ("Paused", &[Resume, Cancel]),
            ("Saved", &[Show]),
            ("Failed", &[Retry]),
            ("Cancelled", &[Retry]),
        ];
        for (status, (words, buttons)) in every_status().iter().zip(expected) {
            assert_eq!(status_line(status), words);
            assert_eq!(actions(status), buttons, "{words}");
        }
    }

    #[test]
    fn buttons_send_their_command_for_their_own_job() {
        let cases = [
            (JobStatus::Converting, "queue-pause-7", Command::Pause(7)),
            (JobStatus::Paused, "queue-pause-7", Command::Resume(7)),
            (JobStatus::Waiting, "queue-cancel-7", Command::Cancel(7)),
            (JobStatus::Cancelled, "queue-retry-7", Command::Retry(7)),
        ];
        for (status, key, command) in cases {
            let (mut rt, sent) = window(vec![job(7, status), job(8, JobStatus::Waiting)]);
            rt.click(key);
            assert_eq!(*sent.borrow(), [command]);
        }
    }

    #[test]
    fn header_buttons_appear_only_when_useful() {
        let (rt, _) = window(vec![job(1, JobStatus::Paused)]);
        assert!(
            rt.find("queue-retry-failed").is_none() && rt.find("queue-clear-finished").is_none()
        );

        let (rt, _) = window(vec![job(1, JobStatus::Cancelled)]);
        assert!(
            rt.find("queue-retry-failed").is_none() && rt.find("queue-clear-finished").is_some()
        );

        let (mut rt, sent) = window(vec![job(1, JobStatus::Failed("No.".into()))]);
        rt.click("queue-retry-failed");
        rt.click("queue-clear-finished");
        assert_eq!(
            *sent.borrow(),
            [Command::RetryFailed, Command::ClearFinished]
        );
    }

    #[test]
    fn pause_all_holds_back_waiting_jobs_first_and_resume_all_undoes_it() {
        let jobs = |status: [JobStatus; 3]| (1..).zip(status).map(|(id, s)| job(id, s)).collect();
        let (mut rt, sent) = window(jobs([
            JobStatus::Downloading(progress()),
            JobStatus::Waiting,
            JobStatus::Cancelled,
        ]));
        rt.click("queue-pause-all");
        assert_eq!(*sent.borrow(), [Command::Pause(2), Command::Pause(1)]);

        let (mut rt, sent) = window(jobs([
            JobStatus::Paused,
            JobStatus::Cancelled,
            JobStatus::Paused,
        ]));
        rt.click("queue-pause-all");
        assert_eq!(*sent.borrow(), [Command::Resume(1), Command::Resume(3)]);
    }

    #[test]
    fn the_summary_counts_and_adds_up_speeds() {
        let downloading = || JobStatus::Downloading(progress());
        let jobs: Vec<_> = (1..)
            .zip([downloading(), downloading(), JobStatus::Waiting])
            .map(|(id, status)| job(id, status))
            .collect();
        assert_eq!(
            summary(&jobs),
            "2 downloading \u{b7} 2.4 MB/s total \u{b7} 1 waiting"
        );
        assert_eq!(summary(&[job(1, JobStatus::Cancelled)]), "All done");
    }

    #[test]
    fn what_needs_attention_comes_first() {
        let jobs: Vec<_> = (1..)
            .zip([
                JobStatus::Done("a.mp3".into()),
                JobStatus::Failed("No.".into()),
                JobStatus::Waiting,
                JobStatus::Cancelled,
                JobStatus::Converting,
                JobStatus::Paused,
            ])
            .map(|(id, status)| job(id, status))
            .collect();
        assert_eq!(order(&jobs), [5, 3, 6, 2, 4, 1]);
    }

    #[test]
    fn showing_a_missing_file_explains_instead_of_opening_a_folder() {
        let (mut rt, sent) = window(vec![job(1, JobStatus::Done("music/missing.mp3".into()))]);
        rt.click("queue-show-1");
        assert!(
            rt.state
                .problem
                .as_ref()
                .unwrap()
                .starts_with("missing.mp3 is no longer")
        );
        assert!(sent.borrow().is_empty());
    }

    #[test]
    fn an_empty_list_says_what_to_do() {
        let (rt, _) = window(Vec::new());
        assert!(rt.find("queue-empty").is_some());
        assert!(rt.find("queue-list").is_none());
    }

    #[test]
    fn a_long_list_builds_only_nearby_rows_in_running_order() {
        let (rt, _) = window((1..=800).map(|id| job(id, JobStatus::Waiting)).collect());
        assert!(rect(&rt, "queue-job-1")[1] < rect(&rt, "queue-job-2")[1]);
        assert!(rt.find("queue-job-800").is_none());
    }

    #[test]
    fn nothing_overflows_the_smallest_window_and_failures_wrap() {
        let mut jobs: Vec<_> = (1..)
            .zip(every_status())
            .map(|(id, s)| job(id, s))
            .collect();
        for job in &mut jobs {
            job.request.media.title = Some("A very long title ".repeat(20));
            job.request.media.artist = Some("A very long artist ".repeat(20));
        }
        jobs[5].status = JobStatus::Done(format!("{}.mp3", "long".repeat(60)).into());
        jobs[6].status = JobStatus::Failed("Something went wrong with this one. ".repeat(8));
        let short = job(9, JobStatus::Failed("No.".into()));
        jobs.push(short);
        let (rt, _) = window(jobs);
        for e in rt.elements().iter().filter(|e| e.key.is_some()) {
            let [x, _, w, _] = e.rect;
            assert!(
                x >= -0.5 && x + w <= 480.5,
                "{:?} spans {x} to {}",
                e.key,
                x + w
            );
        }
        let error = |id| rect(&rt, &format!("queue-error-{id}"));
        assert!(error(7)[3] > 2.0 * error(9)[3]);
        let (above, below) = (rect(&rt, "queue-job-9"), rect(&rt, "queue-job-7"));
        assert!(
            (above[1] + above[3] - below[1]).abs() < 1.0,
            "rows neither overlap nor gap"
        );
    }

    #[test]
    fn buttons_are_focusable_and_name_their_download() {
        let (rt, _) = window(vec![job(1, JobStatus::Converting)]);
        let found = rt.find_all_by_role("button", "Pause: Song 1");
        assert_eq!(found.len(), 1);
        assert!(found[0].focusable);
    }

    #[cfg(windows)]
    #[test]
    fn explorer_gets_a_quoted_path_with_backslashes() {
        let command = reveal_command(Path::new("C:/Music/A, B/c d.mp3"));
        let arguments: Vec<_> = command.get_args().collect();
        assert_eq!(arguments, [r#"/select,"C:\Music\A, B\c d.mp3""#]);
    }
}
