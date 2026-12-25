//! Reads what yt-dlp prints.

use crate::{Error, MediaMetadata, Progress, Result};
use serde_json::Value;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    /// `@j {json}`
    Metadata(MediaMetadata),
    /// `@p {json}`
    Progress(Progress),
    /// `@p` with status "finished": conversion comes next.
    Downloaded,
    /// `@f "json string"`: the finished file.
    File(PathBuf),
}

/// Anything unrecognised is `None`, never an error.
pub fn line(line: &str) -> Option<Line> {
    let (tag, json) = line.trim().split_once(' ')?;
    if !matches!(tag, "@j" | "@p" | "@f") {
        return None;
    }
    let value: Value = serde_json::from_str(json).ok()?;
    match tag {
        "@j" => value.is_object().then(|| Line::Metadata(metadata(&value))),
        "@p" => match value["status"].as_str()? {
            "downloading" => Some(Line::Progress(progress(&value))),
            "finished" => Some(Line::Downloaded),
            _ => None,
        },
        _ => value
            .as_str()
            .filter(|path| !path.is_empty())
            .map(|path| Line::File(path.into())),
    }
}

/// Reads `-J --flat-playlist` output: one item, or a playlist's or search's entries.
pub fn resolved(json: &str) -> Result<Vec<MediaMetadata>> {
    let json = json.trim();
    let mut found = Vec::new();
    if !json.is_empty() {
        let value = serde_json::from_str(json)
            .map_err(|_| Error::Source("Couldn't read the site's answer. Try again.".into()))?;
        collect(&value, None, &mut found);
    }
    if found.is_empty() {
        return Err(Error::Source(
            "Nothing was found. Check the link or try other words.".into(),
        ));
    }
    Ok(found)
}

/// The outermost list names the page the link opened, so inner ones keep its name.
fn collect(value: &Value, playlist: Option<String>, found: &mut Vec<MediaMetadata>) {
    if let Some(entries) = value.get("entries") {
        let is_search = value["extractor_key"]
            .as_str()
            .is_some_and(|site| site.contains("Search"));
        let is_playlist = value["_type"] == "playlist" && !is_search;
        let playlist = playlist.or_else(|| text(&value["title"]).filter(|_| is_playlist));
        for entry in entries.as_array().into_iter().flatten() {
            collect(entry, playlist.clone(), found);
        }
    } else if value.is_object() {
        let media = MediaMetadata {
            playlist,
            ..metadata(value)
        };
        if !media.url.is_empty() {
            found.push(media);
        }
    }
}

fn metadata(value: &Value) -> MediaMetadata {
    let text = |keys: &[&str]| keys.iter().find_map(|key| text(&value[*key]));
    let thumbnails = || value["thumbnails"].as_array().into_iter().flatten();
    let last_thumbnail = || thumbnails().rev().find_map(|t| self::text(&t["url"]));
    MediaMetadata {
        id: text(&["id"]).unwrap_or_default(),
        // Outside flat lists `url` is the media file itself, so the page comes first.
        url: text(&["webpage_url", "url"]).unwrap_or_default(),
        // On music sites `track` is the song name, without extras like "(Official Video)".
        title: text(&["track", "title"]),
        artist: text(&["artist", "uploader", "channel"]),
        album: text(&["album"]),
        track: number(&value["track_number"])
            .map(|track| track as u32)
            .filter(|track| *track > 0),
        seconds: number(&value["duration"]),
        thumbnail: small_thumbnail(thumbnails())
            .or_else(|| text(&["thumbnail"]))
            .or_else(last_thumbnail),
        site: text(&["extractor_key", "ie_key"]).unwrap_or_default(),
        playlist: None,
    }
}

/// The smallest one that fills a 48 px square at 2x scaling.
fn small_thumbnail<'a>(thumbnails: impl Iterator<Item = &'a Value>) -> Option<String> {
    thumbnails
        .filter_map(|thumbnail| {
            let width = number(&thumbnail["width"])?;
            let tall = number(&thumbnail["height"]).is_none_or(|height| height >= 96.0);
            let fits = tall && (120.0..=400.0).contains(&width);
            fits.then_some((width, text(&thumbnail["url"])?))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, url)| url)
}

fn progress(value: &Value) -> Progress {
    let get = |key: &str| number(&value[key]);
    let downloaded = get("downloaded_bytes").unwrap_or(0.0);
    let total = get("total_bytes")
        .or_else(|| get("total_bytes_estimate"))
        .filter(|total| *total > 0.0);
    // Size estimates for streams in fragments start out wildly wrong, so count fragments instead.
    let fragments = get("fragment_index").zip(get("fragment_count").filter(|count| *count > 0.0));
    Progress {
        fraction: fragments
            .or(total.map(|total| (downloaded, total)))
            .map(|(done, all)| (done / all).clamp(0.0, 1.0) as f32),
        downloaded: downloaded as u64,
        total: total.map(|total| total as u64),
        // yt-dlp reports 0 until it has measured a speed.
        bytes_per_second: get("speed").filter(|speed| *speed > 0.0),
        eta_seconds: get("eta").map(|eta| eta as u64),
    }
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(String::from)
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().filter(|number| *number >= 0.0)
}

/// Turns yt-dlp's stderr into an error the user can act on.
pub fn error(stderr: &str) -> Error {
    let reason = reason(stderr);
    let lower = reason.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    let source = |message: &str| Error::Source(message.into());
    let network = |detail: &str| Error::Network(detail.into());

    // Order matters: "Private video. Sign in if..." is private, and geo-blocks also say "unavailable".
    if reason.is_empty() {
        source("yt-dlp stopped without saying why. Try again.")
    } else if has(&["ffmpeg", "ffprobe"]) && has(&["not found", "not installed"]) {
        Error::MissingTool {
            tool: "ffmpeg",
            fix: "Check its location in settings, or clear it so Sona can install its own copy."
                .into(),
        }
    } else if has(&["unsupported url"]) {
        source("This link isn't supported. Use the page of a track, video or playlist.")
    } else if has(&[
        "http error 429",
        "too many requests",
        "rate-limit",
        "rate limit",
        "ratelimit",
    ]) {
        Error::RateLimited
    } else if has(&["timed out", "timeout"]) {
        network("the site took too long to answer")
    } else if has(&[
        "getaddrinfo",
        "failed to resolve",
        "name resolution",
        "name or service not known",
        "nodename nor servname",
    ]) {
        network("the site's address couldn't be found")
    } else if has(&[
        "connection reset",
        "connection aborted",
        "connection refused",
        "connection broken",
        "forcibly closed",
        "closed connection",
        "incompleteread",
        "unexpected_eof",
        "network is unreachable",
        "no route to host",
        "actively refused",
        "to proxy",
    ]) {
        network("the connection was refused or dropped")
    } else if has(&["http error 5"]) {
        network("the site is having problems")
    } else if has(&[
        "your country",
        "your region",
        "your location",
        "geo restrict",
        "geo-restrict",
        "geo-block",
    ]) {
        source("This isn't available in your country. A proxy in another country may work.")
    } else if has(&["private"]) {
        source("This is private, so only people its owner invited can open it.")
    } else if has(&["drm"]) {
        source("This is copy-protected (DRM), so it can't be downloaded.")
    } else if has(&["not a bot"]) {
        source(
            "The site wants proof that you're not a bot. Wait a while, or try another network or proxy.",
        )
    } else if has(&[
        "sign in",
        "login",
        "logged in",
        "--cookies",
        "members-only",
        "registered users",
    ]) {
        source("This needs an account on the site, and Sona can't sign in.")
    } else if has(&["http error 404", "http error 410"]) {
        source("This page doesn't exist. Check the link.")
    } else if has(&[
        "video unavailable",
        "been removed",
        "been deleted",
        "no longer available",
        "terminated",
    ]) {
        source("This is no longer available on the site.")
    } else if has(&["requested format is not available"]) {
        source("The site doesn't offer this item in the chosen format. Try another one.")
    } else {
        Error::Source(reason)
    }
}

/// The last error yt-dlp printed, without its prefixes, or the last line when none is marked.
fn reason(stderr: &str) -> String {
    let marked = stderr
        .lines()
        .rev()
        .find_map(|line| line.split_once("ERROR:"))
        .map(|(_, reason)| reason);
    let last = || {
        stderr
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or_default()
    };
    let mut reason = marked.unwrap_or_else(last).trim();
    for noise in ["(caused by", "; please report this issue"] {
        reason = reason.split(noise).next().unwrap_or_default().trim_end();
    }
    // "[soundcloud] artist/private-song: what went wrong": the name mustn't be read as the problem.
    if let Some((site, rest)) = reason
        .strip_prefix('[')
        .and_then(|rest| rest.split_once("] "))
        && !site.contains(' ')
    {
        reason = match rest.split_once(": ") {
            Some((id, problem)) if !id.contains(' ') => problem,
            _ => rest,
        };
    }
    reason.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress_of(text: &str) -> Progress {
        match line(text) {
            Some(Line::Progress(progress)) => progress,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn reads_metadata() {
        let text = r#"@j {"id": "2459491155", "title": "skate & destroy", "uploader": "ance", "track": "skate & destroy", "duration": 80.862, "webpage_url": "https://soundcloud.com/user-923503254/skate-destroy", "thumbnail": "https://i1.sndcdn.com/artworks-original.jpg", "extractor_key": "Soundcloud"}"#;
        let expected = MediaMetadata {
            id: "2459491155".into(),
            url: "https://soundcloud.com/user-923503254/skate-destroy".into(),
            title: Some("skate & destroy".into()),
            artist: Some("ance".into()),
            album: None,
            track: None,
            seconds: Some(80.862),
            thumbnail: Some("https://i1.sndcdn.com/artworks-original.jpg".into()),
            site: "Soundcloud".into(),
            playlist: None,
        };
        assert_eq!(line(text), Some(Line::Metadata(expected)));
    }

    #[test]
    fn prefers_music_tags_and_accepts_any_number() {
        let text = r#"@j {"title": "A - B (Official Video)", "track": "B", "artist": "A", "uploader": "AVEVO", "channel": "C", "album": "D", "track_number": 3.0, "duration": 80}"#;
        let Some(Line::Metadata(media)) = line(text) else {
            panic!()
        };
        assert_eq!(media.title.as_deref(), Some("B"));
        assert_eq!(media.artist.as_deref(), Some("A"));
        assert_eq!(media.album.as_deref(), Some("D"));
        assert_eq!((media.track, media.seconds), (Some(3), Some(80.0)));

        let Some(Line::Metadata(media)) =
            line(r#"@j {"artist": null, "uploader": "", "channel": "C"}"#)
        else {
            panic!()
        };
        assert_eq!(media.artist.as_deref(), Some("C"));
    }

    #[test]
    fn fragments_beat_size_estimates() {
        let first = progress_of(
            r#"@p {"status": "downloading", "downloaded_bytes": 861, "total_bytes_estimate": 7749.0, "speed": 0, "fragment_index": 0, "fragment_count": 9}"#,
        );
        assert_eq!(first.fraction, Some(0.0));
        assert_eq!(
            (first.downloaded, first.total, first.bytes_per_second),
            (861, Some(7749), None)
        );

        let next = progress_of(
            r#"@p {"status": "downloading", "downloaded_bytes": 1885, "total_bytes_estimate": 914823.0, "speed": 0, "fragment_index": 1, "fragment_count": 9}"#,
        );
        assert_eq!(next.fraction, Some(1.0 / 9.0));

        let last = progress_of(
            r#"@p {"status": "downloading", "downloaded_bytes": 1634100, "total_bytes_estimate": 1634100, "speed": 5155645.386153369, "fragment_index": 10, "fragment_count": 9}"#,
        );
        assert_eq!(last.fraction, Some(1.0));
        assert_eq!(last.bytes_per_second, Some(5155645.386153369));
    }

    #[test]
    fn progress_without_fragments() {
        let whole = progress_of(
            r#"@p {"status": "downloading", "downloaded_bytes": 50, "total_bytes": 200, "eta": 4, "fragment_index": null, "fragment_count": null}"#,
        );
        assert_eq!((whole.fraction, whole.eta_seconds), (Some(0.25), Some(4)));

        let unknown = progress_of(
            r#"@p {"status": "downloading", "downloaded_bytes": 50, "total_bytes": null, "speed": null, "eta": null}"#,
        );
        assert_eq!(
            unknown,
            Progress {
                downloaded: 50,
                ..Progress::default()
            }
        );

        let empty = progress_of(r#"@p {"status": "downloading", "total_bytes": 0}"#);
        assert_eq!(empty.fraction, None);
    }

    #[test]
    fn reads_the_end_of_a_download() {
        let finished = r#"@p {"status": "finished", "downloaded_bytes": 1634100, "total_bytes": 1634100, "speed": 9570364.396782842}"#;
        assert_eq!(line(finished), Some(Line::Downloaded));
        assert_eq!(
            line("@f \"C:\\\\Music\\\\2459491155.flac\"\r\n"),
            Some(Line::File(PathBuf::from("C:\\Music\\2459491155.flac")))
        );
    }

    #[test]
    fn ignores_other_lines() {
        for text in [
            "",
            "@p",
            "@p {",
            "@p {}",
            "@p null",
            "@j null",
            "@j 3",
            "@f \"\"",
            "@f 3",
            "@x {}",
            "[download] 5%",
        ] {
            assert_eq!(line(text), None, "{text}");
        }
    }

    #[test]
    fn resolves_a_single_item() {
        let json = r#"{"_type": "video", "id": "2459491155", "title": "skate & destroy", "uploader": "ance", "artist": null, "duration": 80.862, "url": "https://cf-media.sndcdn.com/x.m3u8", "webpage_url": "https://soundcloud.com/user-923503254/skate-destroy"}"#;
        let found = resolved(json).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].url,
            "https://soundcloud.com/user-923503254/skate-destroy"
        );
        assert_eq!(found[0].artist.as_deref(), Some("ance"));
    }

    #[test]
    fn resolves_nested_lists() {
        let json = r#"{"_type": "playlist", "id": "lofi hip hop", "entries": [
            {"_type": "url", "ie_key": "Youtube", "id": "rFZHOHl-L8A", "url": "https://www.youtube.com/watch?v=rFZHOHl-L8A", "title": "lofi hip hop radio \ud83d\udcda", "duration": null, "channel": "Lofi Girl", "uploader": null, "thumbnails": [{"url": "https://i.ytimg.com/small.jpg"}, {"url": "https://i.ytimg.com/large.jpg"}]},
            null,
            {"_type": "playlist", "entries": [{"id": "2", "url": "https://soundcloud.com/a/b", "title": null}, null]},
            {"_type": "playlist", "entries": null},
            {"id": "no link"}
        ]}"#;
        let found = resolved(json).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].title.as_deref(), Some("lofi hip hop radio 📚"));
        assert_eq!(found[0].artist.as_deref(), Some("Lofi Girl"));
        assert_eq!(
            found[0].thumbnail.as_deref(),
            Some("https://i.ytimg.com/large.jpg")
        );
        assert_eq!(
            (found[0].site.as_str(), found[0].seconds),
            ("Youtube", None)
        );
        assert_eq!(
            (found[1].url.as_str(), &found[1].title),
            ("https://soundcloud.com/a/b", &None)
        );
    }

    #[test]
    fn picks_a_small_cover() {
        // Shapes from yt-dlp 2026: YouTube playlist, SoundCloud, Bandcamp and a list without sizes.
        for (json, expected) in [
            (
                r#"{"thumbnails": [{"url": "168", "width": 168, "height": 94}, {"url": "196", "width": 196, "height": 110}, {"url": "336", "width": 336, "height": 188}]}"#,
                "196",
            ),
            (
                r#"{"thumbnail": "original", "thumbnails": [{"url": "large", "width": 100, "height": 100}, {"url": "t500x500", "width": 500, "height": 500}, {"url": "crop", "width": 400, "height": 400}, {"url": "t300x300", "width": 300, "height": 300}, {"url": "original"}]}"#,
                "t300x300",
            ),
            (
                r#"{"thumbnail": "only", "thumbnails": [{"url": "only"}]}"#,
                "only",
            ),
            (r#"{"thumbnail": "best", "thumbnails": null}"#, "best"),
            (r#"{"thumbnails": [{"url": "a"}, {"url": "b"}]}"#, "b"),
        ] {
            let value = serde_json::from_str(json).unwrap();
            assert_eq!(metadata(&value).thumbnail.as_deref(), Some(expected));
        }
    }

    #[test]
    fn names_the_playlist_but_not_a_search_or_a_single_item() {
        let playlists = |json: &str| -> Vec<Option<String>> {
            let found = resolved(json).unwrap();
            found.into_iter().map(|media| media.playlist).collect()
        };
        let set = r#"{"_type": "playlist", "extractor_key": "SoundcloudSet", "title": "The EP", "entries": [{"url": "a"}, {"_type": "playlist", "title": "Inner", "entries": [{"url": "b"}]}]}"#;
        assert_eq!(
            playlists(set),
            [Some("The EP".into()), Some("The EP".into())]
        );
        for search in ["YoutubeSearch", "SoundcloudSearch", "YoutubeSearchURL"] {
            let json = format!(
                r#"{{"_type": "playlist", "extractor_key": "{search}", "title": "words", "entries": [{{"url": "a"}}]}}"#
            );
            assert_eq!(playlists(&json), [None], "{search}");
        }
        assert_eq!(playlists(r#"{"url": "a", "title": "Song"}"#), [None]);
    }

    #[test]
    fn nothing_found_is_an_error() {
        for json in [
            "null",
            "",
            "\n",
            "{}",
            r#"{"entries": []}"#,
            r#"{"entries": [null]}"#,
        ] {
            let Err(Error::Source(message)) = resolved(json) else {
                panic!("{json}")
            };
            assert!(message.starts_with("Nothing was found"), "{json}");
        }
        assert!(matches!(resolved("<html>"), Err(Error::Source(_))));
    }

    #[test]
    fn sorts_errors_by_what_helps() {
        let kind = |stderr: &str| match error(stderr) {
            Error::MissingTool { tool, .. } => tool,
            Error::RateLimited => "limited",
            Error::Network(_) => "network",
            Error::Source(message) => {
                let known = [
                    "supported",
                    "country",
                    "private",
                    "DRM",
                    "bot",
                    "account",
                    "exist",
                    "no longer",
                    "format",
                    "why",
                ];
                known
                    .into_iter()
                    .find(|word| message.contains(word))
                    .unwrap_or("other")
            }
            _ => "unexpected",
        };
        for (stderr, expected) in [
            (
                "ERROR: [youtube] a: HTTP Error 429: Too Many Requests (caused by <HTTPError 429: Too Many Requests>)",
                "limited",
            ),
            (
                "ERROR: [youtube] a: Video unavailable. This content isn't available, try again later. The current session has been rate-limited by YouTube for up to an hour.",
                "limited",
            ),
            (
                "ERROR: [youtube] a: Unable to download API page: The read operation timed out",
                "network",
            ),
            (
                "ERROR: [generic] Unable to download webpage: [Errno 11001] getaddrinfo failed (caused by TransportError('x'))",
                "network",
            ),
            (
                "ERROR: Unable to download webpage: ('Connection aborted.', ConnectionResetError(10054, 'x'))",
                "network",
            ),
            (
                "ERROR: [soundcloud] a/b: Unable to download JSON metadata: HTTP Error 503: Service Unavailable",
                "network",
            ),
            (
                "ERROR: Postprocessing: ffprobe and ffmpeg not found. Please install or provide the path using --ffmpeg-location",
                "ffmpeg",
            ),
            (
                "ERROR: You have requested merging of multiple formats but ffmpeg is not installed. Aborting",
                "ffmpeg",
            ),
            (
                "ERROR: Unsupported URL: https://example.com/private-login",
                "supported",
            ),
            (
                "ERROR: [youtube] a: Private video. Sign in if you've been granted access to this video.",
                "private",
            ),
            (
                "ERROR: [youtube] a: Video unavailable. The uploader has not made this video available in your country",
                "country",
            ),
            (
                "ERROR: [youtube] a: Video unavailable. This video has been removed by the uploader",
                "no longer",
            ),
            (
                "ERROR: [youtube] a: Sign in to confirm you’re not a bot. Use --cookies-from-browser",
                "bot",
            ),
            (
                "ERROR: [youtube] a: Sign in to confirm your age.",
                "account",
            ),
            (
                "ERROR: [DRM] The requested site is known to use DRM protection.",
                "DRM",
            ),
            (
                "ERROR: [soundcloud] tina/private-dancer: Unable to download JSON metadata: HTTP Error 404: Not Found (caused by <HTTPError 404: Not Found>)",
                "exist",
            ),
            (
                "ERROR: [youtube] a: Requested format is not available. Use --list-formats",
                "format",
            ),
            ("", "why"),
            ("\r\n", "why"),
            ("ERROR: ", "why"),
        ] {
            assert_eq!(kind(stderr), expected, "{stderr}");
        }
    }

    #[test]
    fn unknown_errors_keep_only_the_reason() {
        let stderr = "ERROR: [a] b: First\nWARNING: x\nERROR: [bandcamp] song: Unable to extract data; please report this issue on https://github.com (caused by KeyError('x'))\nWARNING: y\n";
        assert_eq!(
            error(stderr),
            Error::Source("Unable to extract data".into())
        );
        assert_eq!(
            error("Traceback:\nOSError: broken\n\n"),
            Error::Source("OSError: broken".into())
        );
    }
}
