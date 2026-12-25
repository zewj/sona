//! Sona's window. Views read `Ui` and send `Command`s, and never touch the engine directly.

pub mod banner;
pub mod components;
pub mod history;
pub mod input;
pub mod playlists;
pub mod queue;
pub mod results;
pub mod root;
pub mod scenes;
pub mod settings;
pub mod sidebar;
pub mod source;
pub mod state;
pub mod theme;

pub use root::view;
pub use state::{Screen, Ui};
