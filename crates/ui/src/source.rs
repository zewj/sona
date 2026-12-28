//! Which site a link or a song belongs to.

use crate::components::icons;
use rune::Icon;
use sona_core::SearchSite;
use sona_core::ingest::{self, Ingest};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    YouTube,
    SoundCloud,
    Bandcamp,
    Spotify,
    Other,
}

impl Source {
    pub fn of(url: &str) -> Self {
        let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let host = host.to_ascii_lowercase();
        let is = |site: &str| host == site || host.ends_with(&format!(".{site}"));
        if is("youtube.com") || is("youtu.be") {
            Self::YouTube
        } else if is("soundcloud.com") {
            Self::SoundCloud
        } else if is("bandcamp.com") {
            Self::Bandcamp
        } else if is("spotify.com") {
            Self::Spotify
        } else {
            Self::Other
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::YouTube => "YouTube",
            Self::SoundCloud => "SoundCloud",
            Self::Bandcamp => "Bandcamp",
            Self::Spotify => "Spotify",
            Self::Other => "Link",
        }
    }

    pub fn icon(self) -> &'static Icon {
        match self {
            Self::YouTube => &icons::YOUTUBE,
            Self::SoundCloud => &icons::SOUNDCLOUD,
            Self::Bandcamp => &icons::BANDCAMP,
            Self::Spotify => &icons::SPOTIFY,
            Self::Other => &icons::LINK,
        }
    }
}

/// What the ingest box holds, judged by the engine's own rules.
#[derive(Debug, PartialEq, Eq)]
pub enum Typed {
    /// Empty, or something the engine would refuse.
    Unusable,
    Words,
    Links {
        source: Source,
        count: usize,
    },
}

pub fn typed(text: &str) -> Typed {
    match ingest::read(text, SearchSite::YouTube) {
        Ok(Ingest::Links(links)) => Typed::Links {
            source: Source::of(&links[0]),
            count: links.len(),
        },
        Ok(Ingest::Search { .. }) => Typed::Words,
        Err(_) => Typed::Unusable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_are_known_by_host_only() {
        for (url, source) in [
            ("https://www.youtube.com/watch?v=1", Source::YouTube),
            ("https://youtu.be/1", Source::YouTube),
            ("https://m.soundcloud.com/a/b", Source::SoundCloud),
            ("https://artist.bandcamp.com/album/x", Source::Bandcamp),
            ("https://open.spotify.com/track/1", Source::Spotify),
            ("https://notyoutube.com/", Source::Other),
            ("https://example.com/?u=https://youtube.com", Source::Other),
        ] {
            assert_eq!(Source::of(url), source, "{url}");
        }
    }

    #[test]
    fn links_are_told_from_words() {
        assert_eq!(typed("  "), Typed::Unusable);
        assert_eq!(typed("blue in green"), Typed::Words);
        assert_eq!(
            typed("youtu.be/1\nhttps://soundcloud.com/a/b"),
            Typed::Links {
                source: Source::YouTube,
                count: 2
            }
        );
    }
}
