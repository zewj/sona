//! Decides whether typed text is links or a search, and when to retry.

use crate::{Error, Result, SearchSite};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub enum Ingest {
    Links(Vec<String>),
    /// The yt-dlp target, such as `ytsearch5:words`.
    Search {
        query: String,
        target: String,
    },
}

const BARE_SITES: [&str; 5] = [
    "youtube.com",
    "youtu.be",
    "soundcloud.com",
    "bandcamp.com",
    "spotify.com",
];

pub fn read(text: &str, site: SearchSite) -> Result<Ingest> {
    let query = text.trim();
    if query.is_empty() {
        return Err(input("Paste a link or type something to search for."));
    }

    let words: Vec<&str> = query.split_whitespace().collect();
    let mut links = Vec::new();
    let mut link_words = 0;
    for link in words.iter().filter_map(|word| parse_link(word)) {
        link_words += 1;
        if !links.contains(&link) {
            links.push(link);
        }
    }

    if link_words == words.len() {
        return Ok(Ingest::Links(links));
    }
    if words
        .iter()
        .all(|word| parse_link(word).is_some() || is_unusable_link(word))
    {
        return Err(input(
            "Sona can't open that link. Paste a full link that starts with https:// or http://.",
        ));
    }
    if link_words > 0 {
        return Err(input(
            "Links and words are mixed. Paste only links, or type only words.",
        ));
    }

    let prefix = match site {
        SearchSite::YouTube => "ytsearch5:",
        SearchSite::SoundCloud => "scsearch5:",
    };
    Ok(Ingest::Search {
        query: query.to_owned(),
        target: format!("{prefix}{query}"),
    })
}

fn input(message: &str) -> Error {
    Error::Input(message.to_owned())
}

/// The link with its scheme and host in lower case, or `None` if the word isn't a link.
fn parse_link(word: &str) -> Option<String> {
    let (scheme, rest) = match word.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => ("https", rest),
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => ("http", rest),
        _ => ("https", word),
    };
    let has_scheme = rest.len() != word.len();

    let (authority, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let (login, address) = authority.split_at(authority.rfind('@').map_or(0, |at| at + 1));
    let address = address.to_ascii_lowercase();
    let host = match address.rsplit_once(':') {
        Some((host, port)) if port.bytes().all(|b| b.is_ascii_digit()) => host,
        _ => &address,
    };

    let valid = if has_scheme {
        host.contains(char::is_alphanumeric)
    } else {
        login.is_empty() && is_bare_site(host)
    };
    valid.then(|| format!("{scheme}://{login}{address}{path}"))
}

fn is_bare_site(host: &str) -> bool {
    BARE_SITES.iter().any(|site| {
        host.strip_suffix(site).is_some_and(|sub| {
            sub.is_empty() || sub.strip_suffix('.').is_some_and(|sub| !sub.is_empty())
        })
    })
}

/// Looks like a link, but one `parse_link` refuses: another scheme, or no host.
fn is_unusable_link(word: &str) -> bool {
    word.split_once(':').is_some_and(|(scheme, rest)| {
        let known = ["http", "https", "file", "ftp"];
        known.iter().any(|name| scheme.eq_ignore_ascii_case(name))
            || (rest.starts_with("//")
                && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && scheme
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b)))
    })
}

/// How long to wait before attempt `attempt` (the first retry is 1), or `None` to give up.
pub fn retry_delay(error: &Error, attempt: u32) -> Option<Duration> {
    let seconds: [u64; 4] = match error {
        Error::Network(_) => [2, 5, 15, 40],
        Error::RateLimited => [30, 60, 120, 240],
        _ => return None,
    };
    let index = attempt.checked_sub(1)? as usize;
    seconds.get(index).copied().map(Duration::from_secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links(text: &str) -> Vec<String> {
        match read(text, SearchSite::YouTube) {
            Ok(Ingest::Links(links)) => links,
            other => panic!("{text:?} gave {other:?}"),
        }
    }

    fn assert_search(text: &str) {
        let query = text.trim().to_owned();
        let target = format!("ytsearch5:{query}");
        assert_eq!(
            read(text, SearchSite::YouTube),
            Ok(Ingest::Search { query, target })
        );
    }

    fn error(text: &str) -> String {
        match read(text, SearchSite::YouTube) {
            Err(Error::Input(message)) => message,
            other => panic!("{text:?} gave {other:?}"),
        }
    }

    #[test]
    fn links_keep_order_without_duplicates() {
        assert_eq!(
            links(
                "\r\n https://b.com/2\r\nhttps://a.com/1\thttps://b.com/2\u{3000}http://a.com/1\n"
            ),
            ["https://b.com/2", "https://a.com/1", "http://a.com/1"]
        );
        assert_eq!(
            links("youtu.be/x https://youtu.be/x"),
            ["https://youtu.be/x"]
        );
    }

    #[test]
    fn links_change_only_scheme_and_host_case() {
        for (text, link) in [
            (
                "HTTPS://YouTube.com/watch?v=AbC",
                "https://youtube.com/watch?v=AbC",
            ),
            ("https://Me:Pw@Host.com:80/A", "https://Me:Pw@host.com:80/A"),
            ("http://[::1]:80/a", "http://[::1]:80/a"),
            ("https://例え.jp/曲?q=é#ü", "https://例え.jp/曲?q=é#ü"),
            (
                "https://a.com?u=http://B.com",
                "https://a.com?u=http://B.com",
            ),
        ] {
            assert_eq!(links(text), [link]);
        }
    }

    #[test]
    fn bare_links_to_known_sites_get_a_scheme() {
        for text in [
            "youtube.com/watch?v=AbC",
            "www.youtube.com/playlist?list=PL1",
            "m.youtube.com/watch?v=1",
            "music.youtube.com/watch?v=1",
            "youtu.be/AbC",
            "soundcloud.com/a/b",
            "m.soundcloud.com/a/b",
            "some-artist.bandcamp.com/album/x",
            "some-artist.bandcamp.com",
            "open.spotify.com/track/4cOd",
        ] {
            assert_eq!(links(text), [format!("https://{text}")]);
        }
        assert_eq!(
            links("Youtube.com/watch?v=AbC"),
            ["https://youtube.com/watch?v=AbC"]
        );
    }

    #[test]
    fn titles_are_searches() {
        for text in [
            "daft punk",
            "  Björk – Jóga\n",
            "夜に駆ける",
            "🎵",
            "line one\nline two",
            "Mr. Brightside",
            "Re:Zero",
            "will.i.am",
            "Symphony No.5: Allegro",
            "AC//DC",
            "song: http://",
            "example.com/song",
            "notyoutube.com/x",
            ".youtube.com/x",
            "youtube.com.evil.example/x",
            "youtube.com@evil.example/x",
            "ytsearch50:cats",
            "ytsearch50: many cats",
            "scsearchall:cats",
            "--exec",
        ] {
            assert_search(text);
        }
    }

    #[test]
    fn soundcloud_has_its_own_search() {
        assert_eq!(
            read(" a b ", SearchSite::SoundCloud),
            Ok(Ingest::Search {
                query: "a b".into(),
                target: "scsearch5:a b".into()
            })
        );
    }

    #[test]
    fn links_mixed_with_words_are_refused() {
        for text in [
            "cats https://a.com/1",
            "https://a.com/1\ncats",
            "youtu.be/x 夜",
        ] {
            assert!(error(text).contains("only links"), "{text}");
        }
    }

    #[test]
    fn empty_text_is_refused() {
        for text in ["", " \t\r\n", "\u{3000}"] {
            assert!(error(text).contains("Paste a link"));
        }
    }

    #[test]
    fn unusable_links_are_refused() {
        for text in [
            "file:///etc/passwd",
            "FILE:C:\\music",
            "ftp://a.com/x",
            "ftp:a.com",
            "rtmp://a.com/x",
            "https://",
            "https:///path",
            "http://:80/",
            "https://user@/x",
            "https:a.com",
            "https://a.com/1 file:///x",
        ] {
            assert!(error(text).contains("can't open that link"), "{text}");
        }
    }

    #[test]
    fn temporary_errors_get_four_retries() {
        let delays = |error: Error| -> Vec<Option<u64>> {
            (0..=5)
                .map(|n| retry_delay(&error, n).map(|d| d.as_secs()))
                .collect()
        };
        assert_eq!(
            delays(Error::Network("reset".into())),
            [None, Some(2), Some(5), Some(15), Some(40), None]
        );
        assert_eq!(
            delays(Error::RateLimited),
            [None, Some(30), Some(60), Some(120), Some(240), None]
        );
        assert_eq!(retry_delay(&Error::RateLimited, u32::MAX), None);
    }

    #[test]
    fn lasting_errors_are_not_retried() {
        for error in [
            Error::Source("This video is private".into()),
            Error::Input("bad".into()),
            Error::MissingTool {
                tool: "ffmpeg",
                fix: String::new(),
            },
            Error::Checksum("yt-dlp"),
        ] {
            assert!(!error.is_temporary());
            assert_eq!(retry_delay(&error, 1), None);
        }
    }
}
