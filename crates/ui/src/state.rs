use rune::TextEdit;
use sona_core::{
    Command, Config, DownloadJob, FormatPreset, HistoryEntry, JobId, MediaMetadata, Quality,
    QueueEvent, ToolStatus,
};
use std::rc::Rc;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Screen {
    #[default]
    Queue,
    History,
    Settings,
}

#[derive(PartialEq)]
pub struct Search {
    pub query: String,
    pub results: Vec<MediaMetadata>,
}

/// Everything the window shows.
pub struct Ui {
    pub screen: Screen,
    pub jobs: Vec<DownloadJob>,
    pub history: Vec<HistoryEntry>,
    pub tools: ToolStatus,
    pub resolving: bool,
    pub search: Option<Search>,
    pub problem: Option<String>,
    pub config: Config,

    /// The link or search box.
    pub input: TextEdit,
    pub format: FormatPreset,
    pub quality: Quality,
    pub history_search: TextEdit,

    /// Unsaved edits on the settings screen.
    pub draft: Config,
    pub draft_folder: TextEdit,
    pub draft_template: TextEdit,
    pub draft_proxy: TextEdit,
    pub draft_error: Option<String>,
    /// The "Use my own yt-dlp and ffmpeg" part is unfolded.
    pub tools_open: bool,

    /// The key of the open drop-down list, if any.
    pub open_menu: Option<&'static str>,

    send: Rc<dyn Fn(Command)>,
}

impl Ui {
    pub fn new(config: Config, send: impl Fn(Command) + 'static) -> Self {
        Self {
            screen: Screen::default(),
            jobs: Vec::new(),
            history: Vec::new(),
            tools: ToolStatus::Working("Starting".into()),
            resolving: false,
            search: None,
            problem: None,
            input: TextEdit::default(),
            format: config.format,
            quality: config.quality,
            history_search: TextEdit::default(),
            draft: config.clone(),
            draft_folder: TextEdit::default(),
            draft_template: TextEdit::default(),
            draft_proxy: TextEdit::default(),
            draft_error: None,
            tools_open: false,
            open_menu: None,
            config,
            send: Rc::new(send),
        }
    }

    pub fn send(&self, command: Command) {
        (self.send)(command);
    }

    /// Takes in one engine event. Returns whether anything visible changed.
    pub fn apply(&mut self, event: QueueEvent) -> bool {
        match event {
            QueueEvent::Added(job) => match self.job_mut(job.id) {
                Some(known) => replace(known, job),
                None => {
                    self.jobs.push(job);
                    true
                }
            },
            QueueEvent::Status(id, status) => self
                .job_mut(id)
                .is_some_and(|job| replace(&mut job.status, status)),
            QueueEvent::Metadata(id, media) => self
                .job_mut(id)
                .is_some_and(|job| replace(&mut job.request.media, media)),
            QueueEvent::Removed(id) => {
                let before = self.jobs.len();
                self.jobs.retain(|job| job.id != id);
                self.jobs.len() != before
            }
            QueueEvent::Tools(tools) => replace(&mut self.tools, tools),
            QueueEvent::Resolving(resolving) => replace(&mut self.resolving, resolving),
            QueueEvent::SearchResults { query, results } => {
                replace(&mut self.search, Some(Search { query, results }))
            }
            QueueEvent::History(history) => replace(&mut self.history, history),
            QueueEvent::ConfigSaved(config) => {
                let format = replace(&mut self.format, config.format);
                let quality = replace(&mut self.quality, config.quality);
                replace(&mut self.config, config) || format || quality
            }
            QueueEvent::Problem(problem) => replace(&mut self.problem, Some(problem)),
        }
    }

    fn job_mut(&mut self, id: JobId) -> Option<&mut DownloadJob> {
        self.jobs.iter_mut().find(|job| job.id == id)
    }

    /// Sends the text in the box to the engine and empties it.
    pub fn submit(&mut self) {
        if self.input.text.trim().is_empty() {
            return;
        }
        self.send(Command::Submit {
            text: self.input.text.clone(),
            format: self.format,
            quality: self.quality,
            site: self.config.search_site,
        });
        self.input.clear();
        self.search = None;
        self.problem = None;
    }

    /// Fills the settings draft from the saved config.
    pub fn open_settings(&mut self) {
        self.draft = self.config.clone();
        self.draft_folder = TextEdit::new(self.config.output_dir.to_string_lossy());
        self.draft_template = TextEdit::new(self.config.template.as_str());
        self.draft_proxy = TextEdit::new(self.config.proxy.as_str());
        self.draft_error = None;
        self.open_menu = None;
        self.screen = Screen::Settings;
    }

    /// Checks the draft and sends it, or sets `draft_error`.
    pub fn save_settings(&mut self) {
        let config = self.edited_config();
        match config.validate() {
            Ok(()) => {
                self.send(Command::SaveConfig(config));
                self.draft_error = None;
                self.open_menu = None;
                self.screen = Screen::Queue;
            }
            Err(error) => self.draft_error = Some(error.to_string()),
        }
    }

    fn edited_config(&self) -> Config {
        Config {
            output_dir: self.draft_folder.text.trim().into(),
            template: self.draft_template.text.trim().into(),
            proxy: self.draft_proxy.text.trim().into(),
            ..self.draft.clone()
        }
    }
}

/// Stores the new value and returns whether it was different.
fn replace<T: PartialEq>(current: &mut T, new: T) -> bool {
    let changed = *current != new;
    *current = new;
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use sona_core::{JobRequest, JobStatus, Progress, SearchSite};
    use std::cell::RefCell;

    fn config() -> Config {
        Config {
            output_dir: "music".into(),
            template: "{title}.{ext}".into(),
            format: FormatPreset::Mp3,
            quality: Quality::Kbps192,
            search_site: SearchSite::SoundCloud,
            max_downloads: 3,
            proxy: String::new(),
            ytdlp_path: None,
            ffmpeg_path: None,
        }
    }

    fn ui() -> (Ui, Rc<RefCell<Vec<Command>>>) {
        let sent = Rc::new(RefCell::new(Vec::new()));
        let log = sent.clone();
        (
            Ui::new(config(), move |command| log.borrow_mut().push(command)),
            sent,
        )
    }

    fn media(title: &str) -> MediaMetadata {
        MediaMetadata {
            title: Some(title.into()),
            ..Default::default()
        }
    }

    fn request() -> JobRequest {
        JobRequest {
            media: media("Song"),
            format: FormatPreset::Mp3,
            quality: Quality::Best,
        }
    }

    fn job(id: JobId) -> DownloadJob {
        DownloadJob {
            id,
            request: request(),
            status: JobStatus::Waiting,
        }
    }

    /// The first time changes something, the second time doesn't.
    fn apply_twice(ui: &mut Ui, event: QueueEvent) {
        assert!(ui.apply(event.clone()), "{event:?} should change something");
        assert!(
            !ui.apply(event.clone()),
            "a repeated {event:?} should change nothing"
        );
    }

    #[test]
    fn added_keeps_order_and_never_duplicates() {
        let (mut ui, _) = ui();
        apply_twice(&mut ui, QueueEvent::Added(job(1)));
        apply_twice(&mut ui, QueueEvent::Added(job(2)));
        let changed = DownloadJob {
            status: JobStatus::Paused,
            ..job(1)
        };
        apply_twice(&mut ui, QueueEvent::Added(changed.clone()));
        assert_eq!(ui.jobs, [changed, job(2)]);
    }

    #[test]
    fn status_changes_only_its_job() {
        let (mut ui, _) = ui();
        ui.jobs = vec![job(1), job(2)];
        let status = JobStatus::Downloading(Progress {
            fraction: Some(0.5),
            ..Default::default()
        });
        apply_twice(&mut ui, QueueEvent::Status(2, status.clone()));
        assert_eq!(ui.jobs, [job(1), DownloadJob { status, ..job(2) }]);
    }

    #[test]
    fn metadata_changes_only_its_job() {
        let (mut ui, _) = ui();
        ui.jobs = vec![job(1), job(2)];
        apply_twice(&mut ui, QueueEvent::Metadata(1, media("Better title")));
        assert_eq!(ui.jobs[0].request.media, media("Better title"));
        assert_eq!(ui.jobs[1], job(2));
    }

    #[test]
    fn removed_drops_its_job() {
        let (mut ui, _) = ui();
        ui.jobs = vec![job(1), job(2)];
        apply_twice(&mut ui, QueueEvent::Removed(1));
        assert_eq!(ui.jobs, [job(2)]);
    }

    #[test]
    fn unknown_jobs_are_ignored() {
        let (mut ui, _) = ui();
        ui.jobs = vec![job(1)];
        assert!(!ui.apply(QueueEvent::Status(9, JobStatus::Paused)));
        assert!(!ui.apply(QueueEvent::Metadata(9, media("Other"))));
        assert!(!ui.apply(QueueEvent::Removed(9)));
        assert_eq!(ui.jobs, [job(1)]);
    }

    #[test]
    fn tools_resolving_and_problem_are_stored() {
        let (mut ui, _) = ui();
        let failed = ToolStatus::Failed("No connection".into());
        apply_twice(&mut ui, QueueEvent::Tools(failed.clone()));
        apply_twice(&mut ui, QueueEvent::Resolving(true));
        apply_twice(&mut ui, QueueEvent::Problem("Oops".into()));
        assert_eq!(ui.tools, failed);
        assert!(ui.resolving);
        assert_eq!(ui.problem.as_deref(), Some("Oops"));
    }

    #[test]
    fn search_results_replace_the_last_ones() {
        let (mut ui, _) = ui();
        for query in ["one", "two"] {
            let results = vec![media(query)];
            apply_twice(
                &mut ui,
                QueueEvent::SearchResults {
                    query: query.into(),
                    results,
                },
            );
        }
        let search = ui.search.unwrap();
        assert_eq!(
            (search.query.as_str(), search.results),
            ("two", vec![media("two")])
        );
    }

    #[test]
    fn history_is_replaced_whole() {
        let (mut ui, _) = ui();
        let entry = |id| HistoryEntry {
            id,
            request: request(),
            path: "a.mp3".into(),
            finished_at: 0,
            missing: false,
        };
        ui.history = vec![entry(1), entry(2)];
        apply_twice(&mut ui, QueueEvent::History(vec![entry(3)]));
        assert_eq!(ui.history, [entry(3)]);
    }

    #[test]
    fn saved_config_sets_defaults_and_keeps_edits() {
        let (mut ui, _) = ui();
        ui.open_settings();
        ui.draft.max_downloads = 7;
        ui.draft_proxy = TextEdit::new("socks5://127.0.0.1:1080");
        let saved = Config {
            format: FormatPreset::Opus,
            quality: Quality::Best,
            ..config()
        };
        apply_twice(&mut ui, QueueEvent::ConfigSaved(saved.clone()));
        assert_eq!((ui.format, ui.quality), (FormatPreset::Opus, Quality::Best));
        assert_eq!(ui.config, saved);
        assert_eq!(ui.draft.max_downloads, 7);
        assert_eq!(ui.draft_proxy.text, "socks5://127.0.0.1:1080");
        assert_eq!(ui.screen, Screen::Settings);
    }

    #[test]
    fn submit_sends_the_text_and_clears_up() {
        let (mut ui, sent) = ui();
        ui.input = TextEdit::new("some song");
        ui.input.focused = true;
        ui.format = FormatPreset::Flac;
        ui.search = Some(Search {
            query: "old".into(),
            results: vec![],
        });
        ui.problem = Some("old".into());
        ui.submit();
        assert_eq!(
            *sent.borrow(),
            [Command::Submit {
                text: "some song".into(),
                format: FormatPreset::Flac,
                quality: Quality::Kbps192,
                site: SearchSite::SoundCloud,
            }]
        );
        assert_eq!(ui.input.text, "");
        assert!(
            ui.input.focused,
            "the next link can be pasted straight away"
        );
        assert!(ui.search.is_none() && ui.problem.is_none());
    }

    #[test]
    fn submit_ignores_an_empty_box() {
        let (mut ui, sent) = ui();
        ui.input = TextEdit::new(" \n ");
        ui.problem = Some("still here".into());
        ui.submit();
        assert!(sent.borrow().is_empty());
        assert!(ui.problem.is_some());
    }

    #[test]
    fn settings_start_from_the_saved_config() {
        let (mut ui, _) = ui();
        ui.draft.max_downloads = 8;
        ui.draft_folder = TextEdit::new("abandoned edit");
        ui.draft_error = Some("old".into());
        ui.open_settings();
        assert_eq!(ui.screen, Screen::Settings);
        assert_eq!(ui.draft_error, None);
        assert_eq!(ui.edited_config(), config());
    }

    #[test]
    fn edited_config_combines_choices_and_trimmed_text() {
        let (mut ui, _) = ui();
        ui.open_settings();
        ui.draft.format = FormatPreset::Video;
        ui.draft_folder = TextEdit::new(" videos ");
        ui.draft_template = TextEdit::new(" {id}.{ext}\n");
        ui.draft_proxy = TextEdit::new(" http://localhost:1 ");
        let expected = Config {
            format: FormatPreset::Video,
            output_dir: "videos".into(),
            template: "{id}.{ext}".into(),
            proxy: "http://localhost:1".into(),
            ..config()
        };
        assert_eq!(ui.edited_config(), expected);
    }
}
