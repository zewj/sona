//! Turns metadata into a safe relative path.

use crate::{Error, MediaMetadata, Result};
use std::path::PathBuf;

const FIELDS: [&str; 7] = ["artist", "album", "track", "title", "id", "site", "ext"];
const EXT_SUFFIX: &str = ".{ext}";
const MAX_BYTES: usize = 180;
const MAX_EXT_BYTES: usize = 16;
const OPENING: [char; 5] = ['(', '[', '（', '【', '「'];
const CLOSING: [char; 5] = [')', ']', '）', '】', '」'];

/// Fills `{artist}`, `{album}`, `{track}`, `{title}`, `{id}`, `{site}` and `{ext}`.
pub fn render(template: &str, media: &MediaMetadata, extension: &str) -> PathBuf {
    let extension: String = extension
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(MAX_EXT_BYTES)
        .collect();
    let present = |text: &str| Some(clean(text.trim())).filter(|text| !is_blank(text));
    let title = media
        .title
        .as_deref()
        .and_then(present)
        .or_else(|| present(&media.id))
        .unwrap_or_else(|| "Untitled".into());
    let value = |field: &str| match field {
        "artist" => media.artist.as_deref().and_then(present),
        "album" => media.album.as_deref().and_then(present),
        // Tags use track 0 to mean "not set".
        "track" => media
            .track
            .filter(|track| *track > 0)
            .map(|track| format!("{track:02}")),
        "title" => Some(title.clone()),
        "id" => present(&media.id),
        "site" => present(&media.site),
        _ => present(&extension),
    };

    let body = template.strip_suffix(EXT_SUFFIX).unwrap_or(template);
    let (folders, file) = body.rsplit_once(['/', '\\']).unwrap_or(("", body));
    let mut path: PathBuf = folders
        .split(['/', '\\'])
        .map(|folder| fill(folder, value))
        .filter(|folder| !is_blank(folder))
        .map(|folder| sanitize(&folder))
        .collect();

    let mut stem = fill(file, value);
    if is_blank(&stem) {
        stem = title.clone();
    }
    let stem = trim_end(&stem);
    path.push(if extension.is_empty() {
        sanitize(stem)
    } else {
        sanitize(&format!("{stem}.{extension}"))
    });
    path
}

/// Rejects unknown fields, unbalanced braces, and templates without `{title}` or `{id}`, or not ending in `.{ext}`.
pub fn check(template: &str) -> Result<()> {
    let (first, rest) = parse(template);
    for text in std::iter::once(first).chain(rest.iter().map(|(_, text)| *text)) {
        if !text.contains(['{', '}']) {
            continue;
        }
        let unknown = text
            .split_once('{')
            .and_then(|(_, after)| after.split_once('}'))
            .map(|(name, _)| name)
            .filter(|name| !name.contains('{'));
        return Err(Error::Input(match unknown {
            Some(name) => format!(
                "{{{name}}} isn't a field. Use {{artist}}, {{album}}, {{track}}, {{title}}, {{id}}, {{site}} or {{ext}}."
            ),
            None => "A brace is missing its pair. Write each field like {title}.".into(),
        }));
    }
    if !rest
        .iter()
        .any(|(field, _)| matches!(*field, "title" | "id"))
    {
        return Err(Error::Input(
            "Add {title} or {id} so each file gets its own name.".into(),
        ));
    }
    if !template.ends_with(EXT_SUFFIX) {
        return Err(Error::Input("End the file name with .{ext}.".into()));
    }
    Ok(())
}

/// Makes one file or folder name safe on Windows, macOS and Linux.
pub fn sanitize(name: &str) -> String {
    let name = clean(name);
    let name = trim_end(name.trim_start());
    if name.is_empty() {
        return "_".into();
    }
    let fitted = shorten(name, MAX_BYTES);
    if is_reserved(&fitted) {
        format!("_{}", shorten(&fitted, MAX_BYTES - 1))
    } else {
        fitted
    }
}

/// The text before the first field, then each field with the text after it. Unknown fields stay as text.
fn parse(template: &str) -> (&str, Vec<(&'static str, &str)>) {
    let mut fields: Vec<(&'static str, usize, usize)> = Vec::new();
    for (open, _) in template.match_indices('{') {
        let after = &template[open + 1..];
        let field = FIELDS.into_iter().find(|field| {
            after
                .strip_prefix(field)
                .is_some_and(|rest| rest.starts_with('}'))
        });
        if let Some(field) = field {
            fields.push((field, open, open + field.len() + 2));
        }
    }
    let text_end = |index: usize| {
        fields
            .get(index)
            .map_or(template.len(), |(_, open, _)| *open)
    };
    let rest = fields
        .iter()
        .enumerate()
        .map(|(index, (field, _, end))| (*field, &template[*end..text_end(index + 1)]))
        .collect();
    (&template[..text_end(0)], rest)
}

fn fill(segment: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let (first, rest) = parse(segment);
    let mut filled = String::new();
    let mut gap = first.to_string();
    let mut at_start = true;
    for (index, (field, text)) in rest.iter().enumerate() {
        if let Some(value) = value(field) {
            filled += &gap;
            filled += &value;
            gap = text.to_string();
            at_start = false;
        } else {
            gap = close_gap(&gap, text, at_start, index + 1 == rest.len());
        }
    }
    filled + &gap
}

/// Joins the text around a missing field, dropping its brackets and the separator it no longer needs.
fn close_gap(before: &str, after: &str, at_start: bool, at_end: bool) -> String {
    let (mut before, mut after) = (before.trim_end_matches('#'), after);
    while let Some(inner) = OPENING
        .into_iter()
        .zip(CLOSING)
        .find_map(|(open, close)| Some((before.strip_suffix(open)?, after.strip_prefix(close)?)))
    {
        (before, after) = inner;
    }

    let is_separator = |c: char| {
        !OPENING.contains(&c)
            && !CLOSING.contains(&c)
            && (c.is_whitespace() || c.is_ascii_punctuation() || "–—·•".contains(c))
    };
    let head = before.trim_end_matches(is_separator);
    let tail = after.trim_start_matches(is_separator);
    let left = &before[head.len()..];
    let right = &after[..after.len() - tail.len()];

    let nothing_before = head.ends_with(OPENING) || head.is_empty() && at_start;
    let nothing_after = tail.starts_with(CLOSING) || tail.is_empty() && at_end;
    let keep = if nothing_before || nothing_after {
        ""
    } else if right.len() >= left.len() || !right.is_empty() && tail.starts_with(OPENING) {
        right
    } else {
        left
    };
    format!("{head}{keep}{tail}")
}

fn clean(text: &str) -> String {
    text.chars()
        // Text direction overrides can disguise a file's real extension.
        .filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect()
}

fn trim_end(text: &str) -> &str {
    text.trim_end_matches(|c: char| c == '.' || c.is_whitespace())
}

fn is_blank(text: &str) -> bool {
    trim_end(text).is_empty()
}

/// Cuts the name to `max` bytes, taking the bytes from before the extension.
fn shorten(name: &str, max: usize) -> String {
    if name.len() <= max {
        return name.into();
    }
    let extension = name
        .rfind('.')
        .map(|dot| &name[dot..])
        .filter(|ext| (2..=MAX_EXT_BYTES + 1).contains(&ext.len()))
        .filter(|ext| ext[1..].bytes().all(|b| b.is_ascii_alphanumeric()))
        .unwrap_or("");
    let stem = &name[..name.len() - extension.len()];
    let stem = &stem[..stem.floor_char_boundary(max - extension.len())];
    format!("{}{extension}", trim_end(stem))
}

fn is_reserved(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or(name).trim_end();
    let base = base.to_ascii_uppercase();
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&base.as_str()) {
        return true;
    }
    // Windows also reserves the superscript digits.
    base.strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"))
        .and_then(|number| number.parse::<char>().ok())
        .is_some_and(|c| c.is_ascii_digit() || "¹²³".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DEFAULT_TEMPLATE;
    use std::path::{Component, Path};

    fn song() -> MediaMetadata {
        MediaMetadata {
            id: "abc123".into(),
            title: Some("Song".into()),
            artist: Some("Band".into()),
            album: Some("Record".into()),
            track: Some(3),
            site: "YouTube".into(),
            ..Default::default()
        }
    }

    fn only_title() -> MediaMetadata {
        MediaMetadata {
            title: Some("Song".into()),
            ..Default::default()
        }
    }

    #[track_caller]
    fn assert_renders(template: &str, media: &MediaMetadata, expected: &str) {
        assert_eq!(render(template, media, "mp3"), Path::new(expected));
    }

    #[test]
    fn fills_every_field() {
        assert_renders(DEFAULT_TEMPLATE, &song(), "Band/Record/03 - Song.mp3");
        assert_renders(
            "{site}/{ext}/{title} [{id}].{ext}",
            &song(),
            "YouTube/mp3/Song [abc123].mp3",
        );
        assert_renders("Music\\{title}.{ext}", &song(), "Music/Song.mp3");
        let late = MediaMetadata {
            track: Some(112),
            ..song()
        };
        assert_renders("{track}.{ext}", &late, "112.mp3");
    }

    #[test]
    fn missing_fields_leave_nothing_behind() {
        for template in [
            DEFAULT_TEMPLATE,
            "{track} - {title}.{ext}",
            "{track}. {title}.{ext}",
            "[{track}] {title}.{ext}",
            "#{track} {title}.{ext}",
            "{title} ({album}).{ext}",
            "{title} - {artist}.{ext}",
            "{title} ({album} - {track}).{ext}",
            "{title} [({album})].{ext}",
            "{title}【{album}】.{ext}",
            "{artist} - {album} - {title}.{ext}",
            "{artist}{album}_{title}.{ext}",
            "({artist}) [{album}]/_{album}_/{title}.{ext}",
        ] {
            assert_renders(template, &only_title(), "Song.mp3");
        }
        let blank = MediaMetadata {
            artist: Some(" \t".into()),
            album: Some(String::new()),
            track: Some(0),
            ..only_title()
        };
        assert_renders(DEFAULT_TEMPLATE, &blank, "Song.mp3");
    }

    #[test]
    fn missing_field_between_others_keeps_one_separator() {
        let media = MediaMetadata {
            album: None,
            track: None,
            ..song()
        };
        for (template, expected) in [
            ("{artist} - {album} - {title}.{ext}", "Band - Song.mp3"),
            ("{artist} {track} - {title}.{ext}", "Band - Song.mp3"),
            ("{artist} - {track} {title}.{ext}", "Band - Song.mp3"),
            ("{artist} #{track} {title}.{ext}", "Band Song.mp3"),
            ("{artist} - {album} ({title}).{ext}", "Band (Song).mp3"),
            ("{artist} ({album}) - {title}.{ext}", "Band - Song.mp3"),
            ("({artist} - {album}) {title}.{ext}", "(Band) Song.mp3"),
            ("({album} - {artist}) {title}.{ext}", "(Band) Song.mp3"),
            ("Mix {album}/🎵 {track} {title}.{ext}", "Mix/🎵 Song.mp3"),
        ] {
            assert_renders(template, &media, expected);
        }
    }

    #[test]
    fn title_falls_back_to_id_then_untitled() {
        let mut media = MediaMetadata {
            title: Some(" ... ".into()),
            ..song()
        };
        assert_renders("{title}.{ext}", &media, "abc123.mp3");
        media.title = None;
        assert_renders("{title}.{ext}", &media, "abc123.mp3");
        media.id.clear();
        assert_renders("{title}.{ext}", &media, "Untitled.mp3");
        assert_renders("{id}.{ext}", &media, "Untitled.mp3");
    }

    #[test]
    fn metadata_is_never_expanded_or_split() {
        let media = MediaMetadata {
            title: Some("{artist}/{ext}".into()),
            artist: Some("AC/DC {title}".into()),
            album: Some("..\\..\\up".into()),
            ..song()
        };
        assert_renders(
            DEFAULT_TEMPLATE,
            &media,
            "AC_DC {title}/.._.._up/03 - {artist}_{ext}.mp3",
        );
    }

    #[test]
    fn sanitizes_names() {
        for (name, expected) in [
            ("a<b>c:d\"e/f\\g|h?i*j", "a_b_c_d_e_f_g_h_i_j"),
            ("a\0b\nc\u{7f}d\u{85}e", "a_b_c_d_e"),
            ("  Song. . ", "Song"),
            (".hack", ".hack"),
            ("Wait...what", "Wait...what"),
            ("gpj\u{202e}.exe", "gpj.exe"),
            ("", "_"),
            (" ", "_"),
            (".", "_"),
            ("..", "_"),
            ("\u{202e}", "_"),
            ("夜に駆ける", "夜に駆ける"),
            ("봄날", "봄날"),
            ("👩‍👩‍👧 🎶", "👩‍👩‍👧 🎶"),
        ] {
            assert_eq!(sanitize(name), expected, "{name:?}");
        }
    }

    #[test]
    fn avoids_windows_reserved_names() {
        for name in [
            "CON",
            "nul",
            "Aux.txt",
            "prn.tar.gz",
            "COM1",
            "lpt9.mp3",
            "COM¹",
            "CON .mp3",
            "conin$",
        ] {
            assert_eq!(sanitize(name), format!("_{name}"));
        }
        for name in ["CONcert", "COM", "COM10", "Nullify", "a.CON"] {
            assert_eq!(sanitize(name), name);
        }
        let media = MediaMetadata {
            artist: Some("AUX".into()),
            title: Some("con".into()),
            ..song()
        };
        assert_renders("{artist}/{title}.{ext}", &media, "_AUX/_con.mp3");
        assert_eq!(sanitize(&format!("CON{}x", " ".repeat(300))), "_CON");
        assert_eq!(sanitize(&format!("CON.{}", "x".repeat(300))).len(), 180);
    }

    #[test]
    fn long_names_keep_their_extension() {
        assert_eq!(sanitize(&"a".repeat(180)).len(), 180);
        assert_eq!(sanitize(&"a".repeat(181)).len(), 180);
        for letter in ["a", "é", "夜", "🎵"] {
            let name = sanitize(&format!("{}.flac", letter.repeat(300)));
            assert!((176..=180).contains(&name.len()), "{}", name.len());
            let stem = name.strip_suffix(".flac").unwrap();
            assert_eq!(stem.replace(letter, ""), "");

            let media = MediaMetadata {
                title: Some(letter.repeat(300)),
                artist: Some(letter.repeat(300)),
                ..song()
            };
            let path = render("{artist}/{title}.{ext}", &media, "opus");
            assert_eq!(path.extension().unwrap(), "opus");
            assert!(path.iter().all(|part| part.len() <= 180));
        }
        let spaced = format!("{}   {}.mp3", "a".repeat(174), "b".repeat(50));
        assert_eq!(sanitize(&spaced), format!("{}.mp3", "a".repeat(174)));
    }

    #[test]
    fn paths_always_stay_inside_the_folder() {
        let hostile = [
            "..",
            ".",
            "../../etc/passwd",
            "/root",
            "C:\\Windows",
            "\\\\server\\share",
            "C:",
            "...",
            ". .",
            "",
            " ",
            "\0",
            "\n..\n",
            "NUL",
            "{title}",
            "a/../../b",
            "~",
            "\u{202e}..",
            "\u{202e}.\u{202c}.",
            "file:stream",
            "//",
            "COM1.",
        ];
        let templates = [
            DEFAULT_TEMPLATE,
            "../../{title}.{ext}",
            "/{artist}/{title}.{ext}",
            "C:\\{artist}\\..\\{title}.{ext}",
            "\\\\?\\C:\\{title}.{ext}",
            "{artist}{album}/{id}.{ext}",
            "./.{ext}",
            "",
            "/",
            "..",
            "{",
            "{nope}/{title}",
        ];
        for template in templates {
            for value in hostile {
                for extension in ["mp3", "../x", ""] {
                    let media = MediaMetadata {
                        id: value.into(),
                        title: Some(value.into()),
                        artist: Some(value.into()),
                        album: Some(value.into()),
                        site: value.into(),
                        ..Default::default()
                    };
                    let path = render(template, &media, extension);
                    let context = format!("{template:?} {value:?} {path:?}");
                    assert!(path.file_name().is_some(), "{context}");
                    for part in path.components() {
                        let Component::Normal(part) = part else {
                            panic!("{context}");
                        };
                        let part = part.to_str().unwrap();
                        assert_eq!(sanitize(part), part, "{context}");
                    }
                }
            }
        }
    }

    #[test]
    fn checks_templates() {
        for template in [
            DEFAULT_TEMPLATE,
            "{id}.{ext}",
            "{site}/{artist} - {title}.{ext}",
        ] {
            assert_eq!(check(template), Ok(()));
        }
        for (template, expected) in [
            ("{titel}.{ext}", "{titel} isn't a field"),
            ("{Title}.{ext}", "{Title} isn't a field"),
            ("{}{title}.{ext}", "{} isn't a field"),
            ("{title.{ext}", "brace"),
            ("title}.{ext}", "brace"),
            ("{{title}}.{ext}", "brace"),
            ("{title}.{ext", "brace"),
            ("{artist}.{ext}", "Add {title}"),
            ("", "Add {title}"),
            ("{title}", "End the file name"),
            ("{title}{ext}", "End the file name"),
            ("{title}.{ext}/", "End the file name"),
        ] {
            let message = check(template).unwrap_err().to_string();
            assert!(message.contains(expected), "{template}: {message}");
        }
    }
}
