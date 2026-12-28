//! Builds yt-dlp command lines.

use crate::tools::ToolPaths;
use crate::{Config, FormatPreset, JobRequest, Quality, spotify};
use std::ffi::OsString;
use std::path::Path;

// The names must match what `parse::line` reads.
const PROGRESS: &str = "download:@p %(progress.{status,downloaded_bytes,total_bytes,total_bytes_estimate,speed,eta,fragment_index,fragment_count})j";
const METADATA: &str = "before_dl:@j %(.{id,title,artist,uploader,channel,album,track,track_number,duration,webpage_url,thumbnail,thumbnails,extractor_key})j";
const FILE: &str = "after_move:@f %(filepath)j";

/// Downloads one item into `work`, printing the lines `parse::line` reads.
pub fn download(
    request: &JobRequest,
    tools: &ToolPaths,
    config: &Config,
    work: &Path,
) -> Vec<OsString> {
    let mut args = common(tools, config);
    args.extend(["-P".into(), work.into()]);
    // Some sites use a whole file name as the ID, so cap it at 80 bytes.
    push(&mut args, &["-o", "%(id).80B.%(ext)s", "--continue"]);
    push(&mut args, &["--retries", "10", "--fragment-retries", "10"]);
    push(
        &mut args,
        &[
            "--retry-sleep",
            "http:exp=1:10",
            "--retry-sleep",
            "fragment:exp=1:10",
        ],
    );
    // By default yt-dlp skips a missing piece and saves a file with a gap.
    push(&mut args, &["--abort-on-unavailable-fragments"]);

    let format = request.format;
    if format == FormatPreset::Video {
        // Highest resolution first, then the codecs most players can open in an mp4.
        push(&mut args, &["-f", "bestvideo+bestaudio/best"]);
        push(
            &mut args,
            &["-S", "lang,quality,res,fps,vcodec:h264,acodec:aac"],
        );
        push(
            &mut args,
            &["--merge-output-format", "mp4", "--remux-video", "mp4"],
        );
    } else {
        // Sound that is already M4A is copied, not converted again.
        let source = match format {
            FormatPreset::M4a => "bestaudio[ext=m4a]/bestaudio/best",
            _ => "bestaudio/best",
        };
        push(
            &mut args,
            &["-f", source, "-x", "--audio-format", format.extension()],
        );
    }
    if format.has_quality() {
        let quality = match request.quality {
            Quality::Best => "0",
            Quality::Kbps320 => "320K",
            Quality::Kbps192 => "192K",
            Quality::Kbps128 => "128K",
        };
        push(&mut args, &["--audio-quality", quality]);
    }

    push(&mut args, &["--embed-metadata"]);
    if request.media.site == spotify::SITE {
        let tags = [
            ("meta_title", &request.media.title),
            ("meta_artist", &request.media.artist),
        ];
        for (field, value) in tags {
            if let Some(value) = value {
                push(&mut args, &["--parse-metadata", &set_tag(field, value)]);
            }
        }
    }
    // yt-dlp can't put a cover in a WAV file, and fails the download if asked to.
    if format != FormatPreset::Wav {
        push(&mut args, &["--embed-thumbnail"]);
    }
    push(
        &mut args,
        &["--progress", "--newline", "--progress-template", PROGRESS],
    );
    push(&mut args, &["--print", METADATA, "--print", FILE]);
    push(&mut args, &["--", &request.media.url]);
    args
}

/// A `--parse-metadata` rule that sets `field` to exactly `value`.
/// The spaces keep yt-dlp from reading a one-word value as a field name.
fn set_tag(field: &str, value: &str) -> String {
    let value = value.replace('%', "%%").replace(':', "\\:");
    format!(" {value} : %({field})s ")
}

/// Looks up a link or an `ytsearch5:`-style query without downloading, as one JSON document.
pub fn resolve(target: &str, tools: &ToolPaths, config: &Config) -> Vec<OsString> {
    let mut args = common(tools, config);
    push(&mut args, &["-J", "--flat-playlist", "--", target]);
    args
}

fn common(tools: &ToolPaths, config: &Config) -> Vec<OsString> {
    let mut args = Vec::new();
    // --no-playlist only matters for a link that names both a video and a playlist.
    push(
        &mut args,
        &["--ignore-config", "--encoding", "utf-8", "--no-playlist"],
    );
    if let Some(ffmpeg) = &tools.ffmpeg {
        args.extend(["--ffmpeg-location".into(), ffmpeg.into()]);
    }
    if !config.proxy.is_empty() {
        push(&mut args, &["--proxy", &config.proxy]);
    }
    args
}

fn push(args: &mut Vec<OsString>, new: &[&str]) {
    args.extend(new.iter().map(OsString::from));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MediaMetadata, SearchSite};

    const URL: &str = "https://example.com/a";

    fn config(proxy: &str) -> Config {
        Config {
            output_dir: "out".into(),
            template: String::new(),
            format: FormatPreset::M4a,
            quality: Quality::Best,
            search_site: SearchSite::YouTube,
            max_downloads: 3,
            proxy: proxy.into(),
            ytdlp_path: None,
            ffmpeg_path: None,
        }
    }

    fn tools(ffmpeg: Option<&str>) -> ToolPaths {
        ToolPaths {
            ytdlp: "yt-dlp".into(),
            ffmpeg: ffmpeg.map(Into::into),
        }
    }

    fn strings(args: Vec<OsString>) -> Vec<String> {
        args.into_iter()
            .map(|arg| arg.into_string().unwrap())
            .collect()
    }

    #[test]
    fn spotify_names_are_written_to_the_file() {
        assert_eq!(
            set_tag("meta_title", "100%: Go"),
            " 100%%\\: Go : %(meta_title)s "
        );
        let request = |site: &str| JobRequest {
            media: MediaMetadata {
                url: URL.into(),
                title: Some("Song".into()),
                site: site.into(),
                ..Default::default()
            },
            format: FormatPreset::Mp3,
            quality: Quality::Best,
        };
        let args = |site| {
            let work = Path::new("work");
            strings(download(&request(site), &tools(None), &config(""), work))
        };
        assert!(args("Spotify").contains(&" Song : %(meta_title)s ".into()));
        assert!(!args("Youtube").contains(&"--parse-metadata".into()));
    }

    fn download_url(url: &str, format: FormatPreset, quality: Quality) -> Vec<String> {
        let media = MediaMetadata {
            url: url.into(),
            ..Default::default()
        };
        let request = JobRequest {
            media,
            format,
            quality,
        };
        strings(download(
            &request,
            &tools(None),
            &config(""),
            Path::new("work dir"),
        ))
    }

    fn value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
        let at = args.iter().position(|arg| arg == flag)?;
        args.get(at + 1).map(String::as_str)
    }

    #[test]
    fn download_prints_what_the_parser_reads() {
        let args = download_url(URL, FormatPreset::Flac, Quality::Best);
        assert_eq!(args[0], "--ignore-config");
        assert_eq!(value(&args, "-P"), Some("work dir"));
        assert_eq!(value(&args, "-o"), Some("%(id).80B.%(ext)s"));
        assert_eq!(value(&args, "--progress-template"), Some(PROGRESS));
        let prints: Vec<_> = args
            .windows(2)
            .filter(|pair| pair[0] == "--print")
            .map(|pair| pair[1].as_str())
            .collect();
        assert_eq!(prints, [METADATA, FILE]);
        for flag in [
            "--no-playlist",
            "--continue",
            "--progress",
            "--newline",
            "--embed-metadata",
            "--embed-thumbnail",
        ] {
            assert!(args.iter().any(|arg| arg == flag), "{flag}");
        }
    }

    #[test]
    fn audio_presets_extract_and_only_lossy_ones_take_a_quality() {
        for format in [
            FormatPreset::M4a,
            FormatPreset::Mp3,
            FormatPreset::Opus,
            FormatPreset::Flac,
            FormatPreset::Wav,
        ] {
            for (quality, expected) in Quality::ALL.into_iter().zip(["0", "320K", "192K", "128K"]) {
                let args = download_url(URL, format, quality);
                assert!(args.iter().any(|arg| arg == "-x"));
                assert_eq!(value(&args, "--audio-format"), Some(format.extension()));
                assert_eq!(
                    value(&args, "--audio-quality"),
                    format.has_quality().then_some(expected)
                );
            }
        }
    }

    #[test]
    fn wav_gets_tags_but_no_cover() {
        let args = download_url(URL, FormatPreset::Wav, Quality::Best);
        assert!(args.iter().any(|arg| arg == "--embed-metadata"));
        assert!(!args.iter().any(|arg| arg == "--embed-thumbnail"));
    }

    #[test]
    fn video_merges_to_mp4_without_extracting_audio() {
        let args = download_url(URL, FormatPreset::Video, Quality::Kbps128);
        assert_eq!(value(&args, "-f"), Some("bestvideo+bestaudio/best"));
        assert_eq!(value(&args, "--merge-output-format"), Some("mp4"));
        for flag in ["-x", "--audio-format", "--audio-quality"] {
            assert!(!args.iter().any(|arg| arg == flag), "{flag}");
        }
    }

    #[test]
    fn resolve_uses_the_proxy_and_ffmpeg_only_when_set() {
        assert_eq!(
            strings(resolve("ytsearch5:a b", &tools(None), &config(""))),
            [
                "--ignore-config",
                "--encoding",
                "utf-8",
                "--no-playlist",
                "-J",
                "--flat-playlist",
                "--",
                "ytsearch5:a b"
            ]
        );
        let args = strings(resolve(
            URL,
            &tools(Some("tools/bin")),
            &config("socks5://127.0.0.1:1080"),
        ));
        assert_eq!(value(&args, "--ffmpeg-location"), Some("tools/bin"));
        assert_eq!(value(&args, "--proxy"), Some("socks5://127.0.0.1:1080"));
    }

    #[test]
    fn a_target_that_looks_like_a_flag_stays_a_target() {
        let hostile = "--exec=calc";
        for args in [
            download_url(hostile, FormatPreset::Mp3, Quality::Best),
            strings(resolve(hostile, &tools(None), &config(""))),
        ] {
            assert_eq!(args[args.len() - 2..], ["--", hostile]);
            assert_eq!(args.iter().filter(|arg| *arg == hostile).count(), 1);
        }
    }
}
