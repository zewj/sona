//! Owns the queue and runs jobs side by side.

use crate::config::Paths;
use crate::{Command, QueueEvent, Result};
use tokio::sync::mpsc::UnboundedReceiver;

pub struct Engine {}

impl Engine {
    /// Starts the engine on its own threads. Events begin with the saved config, unfinished jobs and history.
    pub fn start(_paths: Paths) -> Result<(Self, UnboundedReceiver<QueueEvent>)> {
        todo!()
    }

    pub fn send(&self, _command: Command) {
        todo!()
    }

    /// Stops every running program and saves unfinished jobs as paused. Blocks briefly.
    pub fn shutdown(self) {
        todo!()
    }
}
