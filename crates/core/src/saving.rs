//! Moves a finished file into the user's folder.

use crate::{Error, Result};
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};

/// Moves `file` to `folder/relative`, adding " (2)" and so on rather than replacing anything.
pub fn save(file: &Path, folder: &Path, relative: &Path) -> Result<PathBuf> {
    let inside = relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    let (true, Some(stem)) = (inside, relative.file_stem()) else {
        return Err(Error::file(
            relative,
            "the file name must stay inside the output folder",
        ));
    };
    fs::metadata(file).map_err(|error| Error::file(file, error))?;

    fs::create_dir_all(folder).map_err(|error| folder_error(folder, error))?;
    let target = folder.join(relative);
    let parent = target.parent().unwrap_or(folder);
    fs::create_dir_all(parent).map_err(|error| folder_error(parent, error))?;

    let reserved =
        reserve(&target, stem.to_owned()).map_err(|error| folder_error(parent, error))?;
    // A failed rename usually means another drive, and copying also gets past some file locks.
    if fs::rename(file, &reserved).is_err() {
        copy_onto(file, &reserved).map_err(|error| folder_error(parent, error))?;
    }
    Ok(reserved)
}

/// Creates an empty file under the first free name, so no other download can take it.
fn reserve(target: &Path, stem: OsString) -> io::Result<PathBuf> {
    let mut candidate = target.to_path_buf();
    let mut number = 2;
    loop {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(_) => return Ok(candidate),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            // Windows reports a folder with this name as "access denied".
            Err(_) if candidate.is_dir() => {}
            Err(error) => return Err(error),
        }
        let mut name = stem.clone();
        name.push(format!(" ({number})"));
        if let Some(extension) = target.extension() {
            name.push(".");
            name.push(extension);
        }
        candidate.set_file_name(name);
        number += 1;
    }
}

fn copy_onto(file: &Path, reserved: &Path) -> io::Result<()> {
    if let Err(error) = fs::copy(file, reserved) {
        let _ = fs::remove_file(reserved);
        return Err(error);
    }
    // The save worked even if the temporary file can't be deleted yet.
    let _ = fs::remove_file(file);
    Ok(())
}

fn folder_error(folder: &Path, error: io::Error) -> Error {
    let reason = match error.kind() {
        ErrorKind::NotFound => {
            "the folder isn't available. Reconnect its drive or choose another folder.".into()
        }
        ErrorKind::PermissionDenied => {
            "Sona isn't allowed to write there. Choose another folder.".into()
        }
        ErrorKind::AlreadyExists | ErrorKind::NotADirectory => {
            "a file is in the way. Move it or choose another folder.".into()
        }
        ErrorKind::StorageFull => {
            "the drive is full. Free up some space or choose another folder.".into()
        }
        _ => error.to_string(),
    };
    Error::file(folder, reason)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("sona-saving-{}-{id}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self, name: &str, contents: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, contents).unwrap();
            path
        }

        fn out(&self) -> PathBuf {
            self.0.join("out")
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn assert_names(error: Error, expected: &Path) {
        let Error::File { path, .. } = error else {
            panic!("{error:?}")
        };
        assert_eq!(path, expected.display().to_string());
    }

    #[test]
    fn creates_folders_and_moves_the_file() {
        let temp = Temp::new();
        let source = temp.file("source", "song");
        let saved = save(&source, &temp.out(), Path::new("Artist/Album/song.mp3")).unwrap();
        assert_eq!(saved, temp.out().join("Artist/Album/song.mp3"));
        assert_eq!(fs::read_to_string(saved).unwrap(), "song");
        assert!(!source.exists());
    }

    #[test]
    fn existing_files_are_untouched_and_the_real_extension_is_kept() {
        let temp = Temp::new();
        fs::create_dir(temp.out()).unwrap();
        let existing = temp.file("out/a. b.mp3", "original");
        for (contents, name) in [("second", "a. b (2).mp3"), ("third", "a. b (3).mp3")] {
            let source = temp.file("source", contents);
            let saved = save(&source, &temp.out(), Path::new("a. b.mp3")).unwrap();
            assert_eq!(saved, temp.out().join(name));
            assert_eq!(fs::read_to_string(saved).unwrap(), contents);
        }
        assert_eq!(fs::read_to_string(existing).unwrap(), "original");
        assert_eq!(
            fs::read_to_string(temp.out().join("a. b (2).mp3")).unwrap(),
            "second"
        );
    }

    #[test]
    fn a_folder_with_the_same_name_counts_as_taken() {
        let temp = Temp::new();
        fs::create_dir_all(temp.out().join("song.mp3")).unwrap();
        let source = temp.file("source", "song");
        let saved = save(&source, &temp.out(), Path::new("song.mp3")).unwrap();
        assert_eq!(saved, temp.out().join("song (2).mp3"));
    }

    #[test]
    fn many_downloads_with_one_name_all_survive() {
        const COUNT: usize = 32;
        let temp = Temp::new();
        let start = Barrier::new(COUNT);
        let saved: Vec<(PathBuf, String)> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..COUNT)
                .map(|index| {
                    let (temp, start) = (&temp, &start);
                    scope.spawn(move || {
                        let contents = format!("song {index}");
                        let source = temp.file(&format!("source {index}"), &contents);
                        start.wait();
                        let saved = save(&source, &temp.out(), Path::new("Artist/song.mp3"));
                        (saved.unwrap(), contents)
                    })
                })
                .collect();
            threads
                .into_iter()
                .map(|thread| thread.join().unwrap())
                .collect()
        });

        let paths: HashSet<_> = saved.iter().map(|(path, _)| path).collect();
        assert_eq!(paths.len(), COUNT);
        for (path, contents) in &saved {
            assert_eq!(&fs::read_to_string(path).unwrap(), contents);
        }
        assert_eq!(
            fs::read_dir(temp.out().join("Artist")).unwrap().count(),
            COUNT
        );
    }

    #[test]
    fn refuses_paths_that_leave_the_folder() {
        let temp = Temp::new();
        let source = temp.file("source", "song");
        let absolute = temp.0.join("song.mp3");
        for path in [
            Path::new("../song.mp3"),
            Path::new("a/../../b.mp3"),
            Path::new(""),
            &absolute,
        ] {
            assert!(save(&source, &temp.out(), path).is_err(), "{path:?}");
        }
        assert!(source.exists());
        assert!(!temp.out().exists());
    }

    #[test]
    fn an_unusable_output_folder_is_named_and_the_source_kept() {
        let temp = Temp::new();
        let source = temp.file("source", "song");
        let folder = temp.file("not a folder", "");
        assert_names(
            save(&source, &folder, Path::new("a/song.mp3")).unwrap_err(),
            &folder,
        );
        assert_eq!(fs::read_to_string(source).unwrap(), "song");
    }

    #[cfg(windows)]
    #[test]
    fn a_missing_drive_is_named() {
        let Some(drive) = ('D'..='Z')
            .map(|c| PathBuf::from(format!("{c}:\\")))
            .find(|d| fs::metadata(d).is_err())
        else {
            return;
        };
        let temp = Temp::new();
        let source = temp.file("source", "song");
        let folder = drive.join("Music");
        assert_names(
            save(&source, &folder, Path::new("song.mp3")).unwrap_err(),
            &folder,
        );
        assert!(source.exists());
    }

    #[test]
    fn a_missing_source_is_named_and_leaves_nothing_behind() {
        let temp = Temp::new();
        let source = temp.0.join("gone");
        assert_names(
            save(&source, &temp.out(), Path::new("song.mp3")).unwrap_err(),
            &source,
        );
        assert!(!temp.out().exists());
    }

    #[test]
    fn copying_fills_the_reservation_and_deletes_the_source() {
        let temp = Temp::new();
        let source = temp.file("source", "song");
        let reserved = temp.file("reserved", "");
        copy_onto(&source, &reserved).unwrap();
        assert_eq!(fs::read_to_string(reserved).unwrap(), "song");
        assert!(!source.exists());
    }

    #[test]
    fn a_failed_copy_removes_the_reservation_and_keeps_the_source() {
        let temp = Temp::new();
        // Copying a folder as a file fails everywhere.
        let source = temp.0.join("source");
        fs::create_dir(&source).unwrap();
        let reserved = temp.file("reserved", "");
        assert!(copy_onto(&source, &reserved).is_err());
        assert!(!reserved.exists());
        assert!(source.exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_source_leaves_nothing_in_the_output_folder() {
        use std::os::windows::fs::OpenOptionsExt;
        let temp = Temp::new();
        let source = temp.file("source", "song");
        let lock = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&source)
            .unwrap();
        assert!(save(&source, &temp.out(), Path::new("song.mp3")).is_err());
        drop(lock);
        assert_eq!(fs::read_dir(temp.out()).unwrap().count(), 0);
        assert_eq!(fs::read_to_string(source).unwrap(), "song");
    }
}
