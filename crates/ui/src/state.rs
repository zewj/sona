use rune::TextEdit;
use sona_core::{Command, Config, DownloadJob, FormatPreset, HistoryEntry, MediaMetadata, Quality, QueueEvent, ToolStatus};
use std::rc::Rc;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Screen {
    #[default]
    Queue,
    History,
    Settings,
}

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
            open_menu: None,
            config,
            send: Rc::new(send),
        }
    }

    pub fn send(&self, command: Command) {
        (self.send)(command);
    }

    /// Takes in one engine event. Returns whether anything visible changed.
    pub fn apply(&mut self, _event: QueueEvent) -> bool {
        todo!()
    }

    /// Sends the text in the box to the engine and empties it.
    pub fn submit(&mut self) {
        todo!()
    }

    /// Fills the settings draft from the saved config.
    pub fn open_settings(&mut self) {
        todo!()
    }

    /// Checks the draft and sends it, or sets `draft_error`.
    pub fn save_settings(&mut self) {
        todo!()
    }
}
