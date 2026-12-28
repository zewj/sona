//! Turns a Spotify song link into the same song on YouTube, since Spotify's own audio is copy-protected.

use crate::{Error, MediaMetadata, Result, tools};
use reqwest::Url;
use serde_json::Value;

/// Marks media whose title, artist and cover came from Spotify and should outlast YouTube's.
pub const SITE: &str = "Spotify";

/// A result this far from the song's length is a different recording.
const MAX_SECONDS_OFF: f64 = 20.0;
const SAME_SECONDS: f64 = 3.0;

pub fn is_link(link: &str) -> bool {
    Url::parse(link).is_ok_and(|url| {
        url.host_str()
            .is_some_and(|host| host == "spotify.com" || host.ends_with(".spotify.com"))
    })
}

/// Reads the song's details from the page Spotify offers for embedding, which needs no account.
pub async fn song(link: &str, proxy: &str) -> Result<MediaMetadata> {
    let id = song_id(link).ok_or_else(|| {
        Error::Input("Only Spotify song links work. Open the song and copy its link.".into())
    })?;
    let page = tools::client(proxy.trim(), true)?
        .get(format!("https://open.spotify.com/embed/track/{id}"))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(tools::network)?
        .text()
        .await
        .map_err(tools::network)?;
    read(&page)
}

/// The words to search YouTube for.
pub fn query(song: &MediaMetadata) -> String {
    let words = [song.artist.as_deref(), song.title.as_deref()];
    let words: Vec<&str> = words.into_iter().flatten().collect();
    format!("ytsearch5:{}", words.join(" "))
}

/// The search result that is most likely the song, carrying Spotify's details.
pub fn pick(song: MediaMetadata, results: Vec<MediaMetadata>) -> Result<MediaMetadata> {
    let wanted = song.seconds.unwrap_or_default();
    let title = plain(song.title.as_deref().unwrap_or_default());
    let best = results
        .into_iter()
        .filter_map(|result| {
            let off = (result.seconds? - wanted).abs();
            let named = plain(result.title.as_deref()?).contains(&title);
            (off <= MAX_SECONDS_OFF).then_some(((!named, off > SAME_SECONDS), result))
        })
        // Ties keep the search's own order.
        .min_by_key(|(rank, _)| *rank);
    let Some((_, found)) = best else {
        return Err(Error::Source(
            "Couldn't find this song on YouTube. Try searching for its name.".into(),
        ));
    };
    Ok(MediaMetadata {
        id: found.id,
        url: found.url,
        ..song
    })
}

/// Lower-case letters and digits only, so punctuation can't hide a match.
fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn song_id(link: &str) -> Option<String> {
    let url = Url::parse(link).ok()?;
    // Links can start with a language, as in /intl-de/track/ID.
    let id = url
        .path_segments()?
        .skip_while(|part| *part != "track")
        .nth(1)?;
    let valid = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric());
    valid.then(|| id.to_owned())
}

fn read(page: &str) -> Result<MediaMetadata> {
    let json = page
        .split_once(r#"id="__NEXT_DATA__""#)
        .and_then(|(_, rest)| rest.split_once('>'))
        .and_then(|(_, rest)| rest.split_once("</script>"))
        .and_then(|(json, _)| serde_json::from_str::<Value>(json).ok())
        .ok_or_else(unreadable)?;
    let props = &json["props"]["pageProps"];
    if props["status"] == 404 {
        return Err(Error::Source(
            "This song doesn't exist on Spotify. Check the link.".into(),
        ));
    }

    let song = &props["state"]["data"]["entity"];
    let artists: Vec<&str> = song["artists"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|artist| artist["name"].as_str())
        .collect();
    let (Some(title), Some(milliseconds), false) = (
        song["name"].as_str(),
        song["duration"].as_f64(),
        artists.is_empty(),
    ) else {
        return Err(unreadable());
    };
    let cover = song["visualIdentity"]["image"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|image| image["maxWidth"] == 300)
        .and_then(|image| image["url"].as_str());
    Ok(MediaMetadata {
        title: Some(title.to_owned()),
        artist: Some(artists.join(", ")),
        seconds: Some(milliseconds / 1000.0),
        thumbnail: cover.map(String::from),
        site: SITE.into(),
        ..Default::default()
    })
}

fn unreadable() -> Error {
    Error::Source(
        "Couldn't read this song's details from Spotify. Try searching for its name.".into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<html><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{"name":"One: Two","artists":[{"name":"A"},{"name":"B"}],"duration":213560,"visualIdentity":{"image":[{"url":"https://i/64","maxWidth":64},{"url":"https://i/300","maxWidth":300}]}}}}}}}</script></html>"#;

    fn result(url: &str, title: &str, seconds: f64) -> MediaMetadata {
        MediaMetadata {
            url: url.into(),
            title: Some(title.into()),
            artist: Some("Uploader".into()),
            seconds: Some(seconds),
            ..Default::default()
        }
    }

    #[test]
    fn song_links_give_an_id() {
        for link in [
            "https://open.spotify.com/track/4cOd?si=x",
            "https://open.spotify.com/intl-de/track/4cOd",
        ] {
            assert!(is_link(link));
            assert_eq!(song_id(link).as_deref(), Some("4cOd"), "{link}");
        }
        assert_eq!(song_id("https://open.spotify.com/album/4cOd"), None);
        assert_eq!(song_id("https://open.spotify.com/track/"), None);
        assert!(!is_link("https://notspotify.com/track/4cOd"));
        assert!(!is_link(
            "https://a.com/?u=https://open.spotify.com/track/4cOd"
        ));
    }

    #[test]
    fn pages_give_the_songs_details() {
        let song = read(PAGE).unwrap();
        assert_eq!(song.title.as_deref(), Some("One: Two"));
        assert_eq!(song.artist.as_deref(), Some("A, B"));
        assert_eq!(song.seconds, Some(213.56));
        assert_eq!(song.thumbnail.as_deref(), Some("https://i/300"));
        assert_eq!(query(&song), "ytsearch5:A, B One: Two");
        assert!(read("<html></html>").is_err());
    }

    #[test]
    fn the_right_recording_wins() {
        let song = read(PAGE).unwrap();
        let picked = pick(
            song.clone(),
            vec![
                result("remix", "One Two (10 hours)", 36000.0),
                result("other", "Something else", 213.0),
                result("video", "A - One: Two (Video)", 225.0),
                result("audio", "ONE TWO", 214.0),
            ],
        )
        .unwrap();
        assert_eq!(picked.url, "audio");
        assert_eq!(
            (picked.title, picked.artist),
            (song.title.clone(), song.artist.clone())
        );
        assert!(pick(song, vec![result("live", "One Two", 400.0)]).is_err());
    }
}
