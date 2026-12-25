//! The download list, and what it says when empty.

use crate::Ui;
use rune::{El, GrowthSpec, ScrollSpec, col, el, row, spacer, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, ScrollBar};
use sona_core::{Command, DownloadJob, JobId, JobStatus, Progress};
use std::path::Path;

/// `layer` takes anything that floats above the window, such as open drop-down lists.
pub fn view(s: &Ui, k: &Kit, _layer: &mut Vec<El>) -> El {
    let page = col().key("queue").w_full().grow(1.0).min_h(0.0);
    if s.jobs.is_empty() {
        return page.px(16.0).center().child(
            text("Paste a link or type what to search for, then press Enter.")
                .key("queue-empty")
                .font(k.ty.body)
                .color(k.c.text_muted)
                .max_w_full()
                .wrap(),
        );
    }

    let mut header = row().w_full().h(44.0).px(16.0).gap(4.0).center_y().child(
        text("Downloads")
            .role("heading")
            .font(k.ty.body_medium)
            .color(k.c.text_base),
    );
    header = header.child(spacer());
    if s.jobs
        .iter()
        .any(|job| matches!(job.status, JobStatus::Failed(_)))
    {
        header = header.child(
            button("Try failed again")
                .on_press(|s: &mut Ui| s.send(Command::RetryFailed))
                .build(k)
                .key("queue-retry-failed"),
        );
    }
    if s.jobs.iter().any(|job| job.status.is_finished()) {
        header = header.child(
            button("Clear finished")
                .on_press(|s: &mut Ui| s.send(Command::ClearFinished))
                .build(k)
                .key("queue-clear-finished"),
        );
    }

    let row_kit = k.clone();
    let rows = col()
        .key("queue-rows")
        .role("list")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            s.jobs.len(),
            76.0,
            |s: &Ui, i| format!("queue-job-{}", newest(s, i).id).into(),
            move |s: &Ui, i| job_row(newest(s, i), &row_kit),
        );
    page.child(header).child(
        col()
            .key("queue-list")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(rows)
            .scroll_bar(k),
    )
}

/// Jobs are stored oldest first.
fn newest(s: &Ui, i: usize) -> &DownloadJob {
    &s.jobs[s.jobs.len() - 1 - i]
}

fn button(label: &str) -> Button {
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
}

fn job_row(job: &DownloadJob, k: &Kit) -> El {
    let media = &job.request.media;
    let title = media.title.as_deref().unwrap_or(&media.url);

    let mut about = row().w_full().gap(8.0);
    if let Some(artist) = &media.artist {
        about = about.child(
            text(artist.as_str())
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate(),
        );
    }
    about = about.child(
        text(job.request.format.label())
            .font(k.ty.small)
            .color(k.c.text_muted),
    );

    let mut top = row().w_full().gap(8.0).center_y().child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(
                text(title)
                    .key(format!("queue-title-{}", job.id))
                    .font(k.ty.body_medium)
                    .color(k.c.text_base)
                    .truncate(),
            )
            .child(about),
    );
    for &action in actions(&job.status) {
        top = top.child(action_button(action, job, title, k));
    }

    let status = text(status_line(&job.status))
        .key(format!("queue-status-{}", job.id))
        .font(k.ty.small);
    let status = match job.status {
        JobStatus::Failed(_) => status.color(k.c.danger.fg).w_full().wrap(),
        _ => status.color(k.c.text_muted).truncate(),
    };

    let mut item = col()
        .role("listitem")
        .w_full()
        .px(16.0)
        .pt(10.0)
        .gap(6.0)
        .child(top)
        .child(status);
    if let JobStatus::Downloading(p) = &job.status {
        item = item.child(
            rune_kit::Progress::new(p.fraction)
                .height(3.0)
                .color(k.c.text_accent)
                .build(k)
                .key(format!("queue-progress-{}", job.id))
                .label("Download progress"),
        );
    }
    item.child(el().w_full().h(1.0).mt(4.0).fill(k.c.border_base))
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

fn action_button(action: Action, job: &DownloadJob, title: &str, k: &Kit) -> El {
    let id = job.id;
    // Pause and Resume share a key so keyboard focus survives the switch.
    let (label, key) = match action {
        Action::Pause => ("Pause", "pause"),
        Action::Resume => ("Resume", "pause"),
        Action::Cancel => ("Cancel", "cancel"),
        Action::Show => ("Show in folder", "show"),
        Action::Retry => ("Try again", "retry"),
    };
    button(label)
        .on_press(move |s: &mut Ui| match action {
            Action::Pause => s.send(Command::Pause(id)),
            Action::Resume => s.send(Command::Resume(id)),
            Action::Cancel => s.send(Command::Cancel(id)),
            Action::Retry => s.send(Command::Retry(id)),
            Action::Show => show(s, id),
        })
        .build(k)
        .key(format!("queue-{key}-{id}"))
        .label(format!("{label}: {title}"))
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
        JobStatus::Retrying {
            attempt,
            in_seconds,
        } => {
            format!(
                "Trying again in {} (attempt {attempt})",
                duration(*in_seconds)
            )
        }
        JobStatus::Paused => "Paused".into(),
        JobStatus::Done(path) => format!("Saved to {}", file_name(path)),
        JobStatus::Failed(message) => message.clone(),
        JobStatus::Cancelled => "Cancelled".into(),
    }
}

fn progress_line(p: &Progress) -> String {
    let mut parts = Vec::new();
    if let Some(fraction) = p.fraction {
        parts.push(format!("{:.0}%", fraction.clamp(0.0, 1.0) * 100.0));
    }
    match p.total {
        Some(total) => parts.push(size_of(p.downloaded, total)),
        None if p.downloaded > 0 => parts.push(format!("{} downloaded", size(p.downloaded))),
        None => {}
    }
    if let Some(speed) = p.bytes_per_second {
        parts.push(format!("{}/s", size(speed as u64)));
    }
    if let Some(seconds) = p.eta_seconds {
        parts.push(format!("{} left", duration(seconds)));
    }
    if parts.is_empty() {
        "Starting".into()
    } else {
        parts.join(", ")
    }
}

fn size_of(downloaded: u64, total: u64) -> String {
    let (downloaded, total) = (size(downloaded), size(total));
    match (downloaded.split_once(' '), total.split_once(' ')) {
        (Some((number, unit)), Some((_, total_unit))) if unit == total_unit => {
            format!("{number} of {total}")
        }
        _ => format!("{downloaded} of {total}"),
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

fn duration(seconds: u64) -> String {
    match (seconds / 3600, seconds / 60 % 60, seconds % 60) {
        (0, 0, s) => format!("{s} s"),
        (0, m, s) => format!("{m} min {s} s"),
        (h, m, _) => format!("{h} h {m} min"),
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
        let k = Kit::neutral(true);
        col()
            .w_full()
            .h_full()
            .fill(k.c.bg_base)
            .child(view(s, &k, &mut Vec::new()))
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
        assert_eq!(size_of(3_100_000, 7_400_000), "3.1 of 7.4 MB");
        assert_eq!(size_of(900_000, 7_400_000), "900 KB of 7.4 MB");
    }

    #[test]
    fn durations_use_at_most_two_units() {
        for (seconds, words) in [
            (0, "0 s"),
            (59, "59 s"),
            (60, "1 min 0 s"),
            (3_599, "59 min 59 s"),
            (3_720, "1 h 2 min"),
        ] {
            assert_eq!(duration(seconds), words);
        }
    }

    #[test]
    fn progress_shows_only_what_is_known() {
        assert_eq!(
            progress_line(&progress()),
            "42%, 3.1 of 7.4 MB, 1.2 MB/s, 4 s left"
        );
        assert_eq!(progress_line(&Progress::default()), "Starting");
        let unknown_size = Progress {
            downloaded: 3_100_000,
            bytes_per_second: Some(80_000.0),
            ..Default::default()
        };
        assert_eq!(progress_line(&unknown_size), "3.1 MB downloaded, 80 KB/s");
    }

    #[test]
    fn every_status_has_its_words_and_buttons() {
        use Action::*;
        let expected: [(&str, &[Action]); 8] = [
            ("Waiting", &[Cancel]),
            ("42%, 3.1 of 7.4 MB, 1.2 MB/s, 4 s left", &[Pause, Cancel]),
            ("Converting", &[Pause, Cancel]),
            ("Trying again in 12 s (attempt 2)", &[Pause, Cancel]),
            ("Paused", &[Resume, Cancel]),
            ("Saved to missing.mp3", &[Show]),
            ("The site said no.", &[Retry]),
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
    fn a_long_list_builds_only_nearby_rows_newest_first() {
        let (rt, _) = window((1..=800).map(|id| job(id, JobStatus::Waiting)).collect());
        assert!(rect(&rt, "queue-job-800")[1] < rect(&rt, "queue-job-799")[1]);
        assert!(rt.find("queue-job-1").is_none());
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
        assert!(rect(&rt, "queue-status-7")[3] > 2.0 * rect(&rt, "queue-status-9")[3]);
        let (above, below) = (rect(&rt, "queue-job-7"), rect(&rt, "queue-job-6"));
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
