//! Keeps cover images on disk for the front end to show.

use crate::config::Paths;
use crate::{Error, MediaMetadata, QueueEvent, Result, tools};
use reqwest::Url;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::fs;
use tokio::sync::Semaphore;
use tokio::sync::mpsc::UnboundedSender;

const EXTENSIONS: [&str; 3] = ["jpg", "png", "webp"];
const MAX_BYTES: usize = 5_000_000;
const TIMEOUT: Duration = Duration::from_secs(15);
const AT_ONCE: usize = 4;
const KEPT: usize = 2000;

/// Passes events on, and follows each cover they name with one `Art` once it is on disk.
pub struct Covers {
    folder: PathBuf,
    events: UnboundedSender<QueueEvent>,
    /// `None` while the proxy is unknown or unusable, so nothing goes out directly by mistake.
    client: Mutex<Option<reqwest::Client>>,
    asked: Mutex<HashSet<String>>,
    slots: Semaphore,
}

impl Covers {
    pub fn new(paths: &Paths, events: UnboundedSender<QueueEvent>) -> Arc<Self> {
        Arc::new(Self {
            folder: paths.art.clone(),
            events,
            client: Mutex::default(),
            asked: Mutex::default(),
            slots: Semaphore::new(AT_ONCE),
        })
    }

    pub fn set_proxy(&self, proxy: &str) {
        let client = tools::client(proxy.trim(), false)
            .inspect_err(|e| tracing::warn!("covers are off: {e}"))
            .ok();
        *lock(&self.client) = client;
    }

    /// The front end may be gone already, which is fine.
    pub fn send(self: &Arc<Self>, event: QueueEvent) {
        let new: Vec<String> = {
            let mut asked = lock(&self.asked);
            media(&event)
                .into_iter()
                .filter_map(|media| media.thumbnail.clone())
                .filter(|url| asked.insert(url.clone()))
                .collect()
        };
        let _ = self.events.send(event);
        for url in new {
            let covers = self.clone();
            tokio::spawn(async move {
                match covers.get(&url).await {
                    Ok(path) => {
                        let _ = covers.events.send(QueueEvent::Art { url, path });
                    }
                    Err(e) => tracing::warn!("no cover: {e}"),
                }
            });
        }
    }

    async fn get(&self, url: &str) -> Result<PathBuf> {
        let name: String = Sha256::digest(url)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        for extension in EXTENSIONS {
            let path = self.folder.join(format!("{name}.{extension}"));
            if fs::try_exists(&path).await.unwrap_or(false) {
                return Ok(path);
            }
        }

        let _slot = self.slots.acquire().await;
        // Read only now, so a cover that waited uses the newest proxy.
        let Some(client) = lock(&self.client).clone() else {
            lock(&self.asked).remove(url);
            return Err(Error::Source("the proxy setting isn't known".into()));
        };
        let bytes = tokio::time::timeout(TIMEOUT, download(&client, url))
            .await
            .map_err(|_| Error::Network("the cover took too long".into()))??;
        let extension =
            extension(&bytes).ok_or_else(|| Error::Source("not a JPEG, PNG or WebP".into()))?;
        let path = self.folder.join(format!("{name}.{extension}"));
        save(&path, &bytes)
            .await
            .map_err(|e| Error::file(&path, e))?;
        Ok(path)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn media(event: &QueueEvent) -> Vec<&MediaMetadata> {
    match event {
        QueueEvent::Added(job) => vec![&job.request.media],
        QueueEvent::Metadata(_, media) => vec![media],
        QueueEvent::SearchResults { results, .. } => results.iter().collect(),
        QueueEvent::History(entries) => entries.iter().map(|e| &e.request.media).collect(),
        _ => Vec::new(),
    }
}

async fn download(client: &reqwest::Client, url: &str) -> Result<Vec<u8>> {
    let url = Url::parse(url)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .ok_or_else(|| Error::Source("the address isn't a web address".into()))?;
    let response = client.get(url).send().await.map_err(tools::network)?;
    let mut response = response.error_for_status().map_err(tools::network)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(tools::network)? {
        if bytes.len() + chunk.len() > MAX_BYTES {
            return Err(Error::Source("the image is too large".into()));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\xff\xd8\xff") {
        Some("jpg")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("webp")
    } else {
        None
    }
}

async fn save(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).await?;
    }
    let part = path.with_extension("part");
    let saved = match fs::write(&part, bytes).await {
        Ok(()) => fs::rename(&part, path).await,
        Err(e) => Err(e),
    };
    if saved.is_err() {
        let _ = fs::remove_file(&part).await;
    }
    saved
}

/// Deletes interrupted downloads and the oldest covers beyond the limit.
pub fn prune(folder: &Path) {
    prune_to(folder, KEPT);
}

fn prune_to(folder: &Path, kept: usize) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let (parts, mut covers): (Vec<_>, Vec<_>) = entries
        .flatten()
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .partition(|(_, path)| path.extension().is_some_and(|e| e == "part"));
    covers.sort();
    let extra = covers.len().saturating_sub(kept);
    for (_, path) in parts.iter().chain(&covers[..extra]) {
        if let Err(e) = std::fs::remove_file(path) {
            tracing::warn!("couldn't delete {}: {e}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    const JPEG: &[u8] = b"\xff\xd8\xff\xe0 picture";

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let name = format!(
                "sona-covers-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            Self(std::env::temp_dir().join(name))
        }

        fn covers(&self, proxy: &str) -> (Arc<Covers>, UnboundedReceiver<QueueEvent>) {
            let (events, receiver) = unbounded_channel();
            let covers = Covers::new(&Paths::in_folder(&self.0), events);
            covers.set_proxy(proxy);
            (covers, receiver)
        }

        fn files(&self) -> usize {
            std::fs::read_dir(self.0.join("art")).map_or(0, |files| files.count())
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[derive(Default)]
    struct Seen {
        lines: Mutex<Vec<String>>,
        now: AtomicUsize,
        most: AtomicUsize,
    }

    /// An HTTP proxy that answers every request with `body` itself.
    async fn proxy(body: Vec<u8>) -> (String, Arc<Seen>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Seen::default());
        let log = seen.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let (seen, body) = (log.clone(), body.clone());
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    while !request.ends_with(b"\r\n\r\n") {
                        request.push(stream.read_u8().await.unwrap());
                    }
                    let now = seen.now.fetch_add(1, Ordering::SeqCst) + 1;
                    seen.most.fetch_max(now, Ordering::SeqCst);
                    let text = String::from_utf8(request).unwrap();
                    lock(&seen.lines).push(text.lines().next().unwrap().to_owned());
                    tokio::time::sleep(Duration::from_millis(30)).await;
                    seen.now.fetch_sub(1, Ordering::SeqCst);
                    let head = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(&body).await;
                });
            }
        });
        (address, seen)
    }

    fn results(urls: &[&str]) -> QueueEvent {
        let media = |url: &&str| MediaMetadata {
            thumbnail: Some((*url).into()),
            ..Default::default()
        };
        QueueEvent::SearchResults {
            query: "q".into(),
            results: urls.iter().map(media).collect(),
        }
    }

    async fn next(events: &mut UnboundedReceiver<QueueEvent>) -> QueueEvent {
        tokio::time::timeout(Duration::from_secs(10), events.recv())
            .await
            .expect("no event")
            .unwrap()
    }

    #[tokio::test]
    async fn downloads_through_the_proxy_once_and_reuses_the_file() {
        let folder = Folder::new();
        let (address, seen) = proxy(JPEG.into()).await;
        // The name can't be resolved, so only the proxy can answer.
        let url = "http://cover.invalid/a";
        let (covers, mut events) = folder.covers(&address);
        covers.send(results(&[url, url]));
        assert_eq!(next(&mut events).await, results(&[url, url]));
        let art = next(&mut events).await;
        let QueueEvent::Art { url: named, path } = &art else {
            panic!("{art:?}")
        };
        assert_eq!(named, url);
        let name = path.file_name().unwrap().to_str().unwrap();
        assert_eq!((name.len(), &name[64..]), (68, ".jpg"));
        assert_eq!(std::fs::read(path).unwrap(), JPEG);
        assert_eq!(*lock(&seen.lines), [format!("GET {url} HTTP/1.1")]);

        covers.send(results(&[url]));
        assert_eq!(next(&mut events).await, results(&[url]));
        assert!(events.try_recv().is_err());

        let (covers, mut events) = folder.covers("not a proxy");
        covers.send(results(&[url]));
        next(&mut events).await;
        assert_eq!(next(&mut events).await, art);
        assert_eq!(lock(&seen.lines).len(), 1);
        assert_eq!(folder.files(), 1);
    }

    #[tokio::test]
    async fn never_connects_directly_when_the_proxy_fails() {
        let folder = Folder::new();
        let (address, seen) = proxy(JPEG.into()).await;
        let direct = format!("{address}/a");
        let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let dead = format!("http://{}", closed.local_addr().unwrap());
        drop(closed);
        for setting in [dead.as_str(), "http://"] {
            let (covers, _events) = folder.covers(setting);
            assert!(covers.get(&direct).await.is_err(), "{setting}");
        }
        assert!(lock(&seen.lines).is_empty());
    }

    #[tokio::test]
    async fn covers_wait_for_a_usable_proxy() {
        let folder = Folder::new();
        let (address, _seen) = proxy(JPEG.into()).await;
        let url = "http://cover.invalid/a";
        let (covers, mut events) = folder.covers("http://");
        covers.send(results(&[url]));
        next(&mut events).await;
        while !lock(&covers.asked).is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        covers.set_proxy(&address);
        covers.send(results(&[url]));
        next(&mut events).await;
        assert!(matches!(next(&mut events).await, QueueEvent::Art { .. }));
    }

    #[tokio::test]
    async fn at_most_four_at_a_time() {
        let folder = Folder::new();
        let (address, seen) = proxy(JPEG.into()).await;
        let urls: Vec<String> = (0..12)
            .map(|n| format!("http://cover.invalid/{n}"))
            .collect();
        let urls: Vec<&str> = urls.iter().map(String::as_str).collect();
        let (covers, mut events) = folder.covers(&address);
        covers.send(results(&urls));
        for _ in 0..=urls.len() {
            next(&mut events).await;
        }
        assert!(seen.most.load(Ordering::SeqCst) <= AT_ONCE);
        assert_eq!(folder.files(), 12);
    }

    #[tokio::test]
    async fn refuses_other_content_sizes_and_schemes() {
        let folder = Folder::new();
        let large = [JPEG, &vec![0; MAX_BYTES]].concat();
        for body in [b"<html>".to_vec(), Vec::new(), large] {
            let (address, _seen) = proxy(body).await;
            let (covers, _events) = folder.covers(&address);
            assert!(covers.get("http://cover.invalid/a").await.is_err());
        }
        let (address, seen) = proxy(JPEG.into()).await;
        let (covers, _events) = folder.covers(&address);
        for url in ["file:///C:/a.jpg", "ftp://cover.invalid/a", "a.jpg", ""] {
            assert!(covers.get(url).await.is_err(), "{url}");
        }
        assert!(lock(&seen.lines).is_empty());
        assert_eq!(folder.files(), 0);
    }

    #[test]
    fn knows_images_by_their_first_bytes() {
        assert_eq!(extension(JPEG), Some("jpg"));
        assert_eq!(extension(b"\x89PNG\r\n\x1a\n..."), Some("png"));
        assert_eq!(extension(b"RIFF\x01\x02\x03\x04WEBPVP8 "), Some("webp"));
        for other in [&b"RIFF\x01\x02\x03\x04WAVE"[..], b"RIFF", b"GIF89a", b""] {
            assert_eq!(extension(other), None);
        }
    }

    #[test]
    fn pruning_keeps_the_newest_and_drops_interrupted_downloads() {
        let folder = Folder::new();
        std::fs::create_dir_all(&folder.0).unwrap();
        for (age, name) in ["new.jpg", "new.part", "old.png", "oldest.webp"]
            .into_iter()
            .enumerate()
        {
            let file = std::fs::File::create(folder.0.join(name)).unwrap();
            let time = std::time::SystemTime::now() - Duration::from_secs(60 * age as u64);
            file.set_modified(time).unwrap();
        }
        prune_to(&folder.0, 2);
        let mut left: Vec<_> = std::fs::read_dir(&folder.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        left.sort();
        assert_eq!(left, ["new.jpg", "old.png"]);
    }
}
