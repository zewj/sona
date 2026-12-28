# Sona

A desktop app for downloading music and video. It uses [yt-dlp](https://github.com/yt-dlp/yt-dlp) to download, ffmpeg to convert, and [Rune](https://github.com/anomalyco/rune) for its window.

Download only what you have the right to: your own uploads, music you bought, or work whose license allows it.

![The queue, with sample songs](docs/queue.png)

## What it does

- Takes links to tracks, albums and playlists from YouTube, SoundCloud and Bandcamp, or words to search for on YouTube or SoundCloud.
- Takes links to single songs on Spotify. Spotify's own audio is copy-protected, so Sona finds the same song on YouTube and names it as Spotify does. The cover saved in the file is YouTube's.
- Saves M4A, MP3, Opus, FLAC, WAV or MP4 video. M4A, MP3 and Opus have a bitrate setting. FLAC or WAV made from a compressed stream is larger but sounds no better.
- Runs up to 8 downloads at once. Each can be paused, resumed, cancelled or retried.
- Adds the title, artist, album, track number and cover art when the site provides them. WAV files get no cover art.
- Keeps a searchable library of finished downloads, as a list or as covers, and groups songs that came from the same playlist.

## Shortcuts

Use Cmd in place of Ctrl on macOS.

| Keys | Action |
| --- | --- |
| `/` or `Ctrl+L` | Go to the link box |
| `Ctrl+V` | Paste a link, from any screen |
| `Enter` | Add the link, or search for the words |
| `Esc` | Clear the box, close the results, or leave the settings |
| `Ctrl+1` to `Ctrl+4` | Queue, Library, Playlists, Settings |
| `Ctrl+B` | Fold the sidebar |

You can also drop a link on the window.

## Platforms

| System | State | ffmpeg |
| --- | --- | --- |
| Windows | Tested on Windows 11 | Sona installs its own copy |
| macOS | Untested | Install it first: `brew install ffmpeg` |
| Linux | Untested | Install it first with your package manager |

Sona installs and updates its own copy of yt-dlp on all three. You can choose your own yt-dlp and ffmpeg in the settings.

yt-dlp needs [Deno](https://deno.com) for some YouTube formats. If a YouTube download fails or its quality is lower than you expect, install Deno and restart Sona. yt-dlp's [guide](https://github.com/yt-dlp/yt-dlp/wiki/EJS) has the details.

## Build and run

You need Git, a recent stable [Rust](https://rustup.rs) and a C compiler. On Windows, the Visual Studio Build Tools with "Desktop development with C++" include one. On Linux, Rune also needs its [runtime libraries](https://github.com/anomalyco/rune/blob/fe9b5cfd5409a32d66958d3ecad4645197ae2c75/crates/rune/README.md#linux-system-packages).

```sh
git clone https://github.com/zewj/sona
cd sona
cargo run --release
```

The finished program is `target/release/sona` (`sona.exe` on Windows). Starting it a second time brings the open window forward.

## Where files go

Downloads go to a folder you choose in the settings, by default your Music folder. Sona keeps its own files here:

| System | Folder |
| --- | --- |
| Windows | `%LOCALAPPDATA%\sona` |
| macOS | `~/Library/Application Support/sona` |
| Linux | `$XDG_DATA_HOME/sona`, or `~/.local/share/sona` |

| Name | Contents |
| --- | --- |
| `config.toml` | Settings |
| `sona.db` | Unfinished downloads and history |
| `sona.log` | Log of the latest run |
| `bin` | Sona's copies of yt-dlp and ffmpeg |
| `work` | Partly downloaded files |

## File names

The default is `{artist}/{album}/{track} - {title}.{ext}`. A `/` starts a new folder.

| Field | Value |
| --- | --- |
| `{artist}` | Artist, or the uploader when there is no artist |
| `{album}` | Album |
| `{track}` | Track number |
| `{title}` | Title |
| `{id}` | The site's ID for the item |
| `{site}` | Name of the site |
| `{ext}` | File extension |

A name needs `{title}` or `{id}`, and must end in `.{ext}`. Fields without a value are left out. Characters that Windows, macOS or Linux don't allow in file names are replaced.

## Development

| Crate | Purpose |
| --- | --- |
| `crates/core` | Queue, yt-dlp and ffmpeg, file names, history. Doesn't use Rune. |
| `crates/ui` | State and views |
| `crates/app` | Starts the engine and opens the window |

[DESIGN.md](DESIGN.md) has the colours, layout and components of the window.

Run the tests with `cargo test --workspace`.

To check the engine against the real sites, run `cargo run -p sona-core --example live -- <empty folder>`. It installs yt-dlp and ffmpeg there, downloads a few songs, a playlist and a video, and tests pausing, resuming and quitting. It takes about a minute.

### Checking the window without opening it

Debug builds can draw the window off screen. These runs don't start the engine or read your downloads and settings:

```sh
cargo run -- --list-scenes
cargo run -- --snap active.png --scene active --settle --size 480x420
cargo run -- --tree active.json --scene active --settle
cargo run -- --script steps.json --frames 60 --every 10 --strip steps.png
```

- `--list-scenes` prints the named states, such as an empty queue or an error.
- `--snap` saves a picture.
- `--tree` saves the elements, their positions and what a screen reader is told.
- `--script` replays input and, with `--strip`, saves the frames side by side.

This `steps.json` types into the link box:

```json
[
  { "t": 0.1, "focus_key": "input-link" },
  { "t": 0.2, "type": "type", "text": "hello", "every": 0.02 }
]
```

Release builds ignore these flags and open the window.

### Updating Rune

Rune is pre-release and its API changes, so `Cargo.toml` pins one commit of its `dev` branch. To move to a newer one:

1. Find the newest commit with `git ls-remote https://github.com/anomalyco/rune dev`.
2. Put it in `rev` for both `rune` and `rune-kit` in the root `Cargo.toml`. They must match, or Cargo builds two copies of Rune that don't work together. Update the commit in the Linux link above too.
3. Run `cargo test --workspace`, then compare `--snap` pictures of the scenes from before and after.

Only `crates/ui` and `crates/app` use Rune.

## License

[MIT](LICENSE). The bundled fonts, [Inter](crates/ui/assets/Inter-LICENSE.txt) and [JetBrains Mono](crates/ui/assets/JetBrainsMono-LICENSE.txt), use the SIL Open Font License.
