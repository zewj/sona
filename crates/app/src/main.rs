#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use rune::{App, AppHandle, AppSpec, ImageCache};
use sona_core::config::Paths;
use sona_core::{Command, Config, Engine};
use sona_ui::Ui;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

const APP_ID: &str = "io.github.zewj.sona";

/// The window exists before the engine, so early commands wait here.
enum Link {
    Waiting(Vec<Command>),
    Running(Engine),
    Stopped,
}

// Rune's quit hook is a plain function, so it can only reach the engine through a static.
static LINK: Mutex<Link> = Mutex::new(Link::Waiting(Vec::new()));

fn link() -> MutexGuard<'static, Link> {
    LINK.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Link {
    fn send(&mut self, command: Command) {
        match self {
            Self::Waiting(commands) => commands.push(command),
            Self::Running(engine) => engine.send(command),
            Self::Stopped => {}
        }
    }
}

fn data_folder() -> Option<PathBuf> {
    dirs::data_local_dir().map(|folder| folder.join("sona"))
}

fn new_ui() -> Ui {
    let saved = if rune::is_headless() {
        None
    } else {
        data_folder()
    };
    // The engine reports a settings file it can't read.
    let config = saved.and_then(|folder| Config::load(&Paths::in_folder(&folder).config).ok());
    Ui::new(config.unwrap_or_default(), |command| link().send(command))
}

fn start_engine(window: &AppHandle<Ui>) -> Result<(), String> {
    let folder = data_folder()
        .ok_or("Couldn't find your user data folder, so nothing can be saved or downloaded.")?;
    let mut link = link();
    let Link::Waiting(commands) = &mut *link else {
        return Ok(());
    };
    let (engine, mut events) =
        Engine::start(Paths::in_folder(&folder)).map_err(|error| error.to_string())?;
    for command in commands.drain(..) {
        engine.send(command);
    }
    *link = Link::Running(engine);

    let window = window.clone();
    std::thread::spawn(move || {
        while let Some(event) = events.blocking_recv() {
            window.update_if(move |ui, _| ui.apply(event));
        }
    });
    Ok(())
}

fn stop_engine() {
    let previous = std::mem::replace(&mut *link(), Link::Stopped);
    if let Link::Running(engine) = previous {
        engine.shutdown();
    }
    rune::release_instance();
}

/// Release builds have no console on Windows, so the log goes to a file that each start replaces.
fn start_log(folder: &Path) {
    let file = fs::create_dir_all(folder).and_then(|()| fs::File::create(folder.join("sona.log")));
    match file {
        Ok(file) => tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(Mutex::new(file))
            .init(),
        Err(error) => eprintln!("Couldn't create the log file: {error}"),
    }
    let show_panic = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        tracing::error!("{panic}");
        show_panic(panic);
    }));
}

fn main() {
    rune::set_app_id(APP_ID);
    if !rune::is_headless() {
        if !rune::single_instance(APP_ID) {
            return;
        }
        if let Some(folder) = data_folder() {
            start_log(&folder);
        }
    }

    let app = App::new(AppSpec {
        min_size: Some((480.0, 420.0)),
        scenes: sona_ui::scenes::SCENES,
        fonts: sona_ui::theme::FONTS,
        families: sona_ui::theme::FONT_FAMILIES,
        setup: Some(|ui, waker| ui.covers.images = Some(ImageCache::new(waker))),
        poll: Some(Ui::poll),
        on_key: Some(sona_ui::root::on_key),
        ..AppSpec::new("Sona", (1040.0, 720.0), new_ui, sona_ui::view)
    });
    let window = app.handle();
    // Headless runs skip on_ready, which keeps them away from the user's downloads.
    app.on_ready(move |_| {
        if let Err(problem) = start_engine(&window) {
            tracing::error!("The engine didn't start: {problem}");
            window.update(move |ui, _| ui.problem = Some(problem));
        }
    })
    .on_quit(|_, _| stop_engine())
    .run();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_sent_before_the_engine_starts_are_kept_in_order() {
        let mut link = Link::Waiting(Vec::new());
        link.send(Command::RetryTools);
        link.send(Command::ClearFinished);
        let Link::Waiting(commands) = link else {
            panic!("the engine isn't running")
        };
        assert_eq!(commands, [Command::RetryTools, Command::ClearFinished]);
    }

    #[test]
    fn commands_after_quitting_are_ignored() {
        let mut link = Link::Stopped;
        link.send(Command::RetryFailed);
        assert!(matches!(link, Link::Stopped));
    }
}
