# Sona's window

Reading this as: a desktop music tool for people who collect music, in a quiet hi-fi equipment style.
Dials: ENERGY 1 / RHYTHM 1 / MOTION 2. The covers bring the colour, so everything around them stays still and dark.

## Tokens

They live in `crates/ui/src/theme.rs`. Views read them through `theme()` and never write a colour of their own.

| Token | Value | Use |
| --- | --- | --- |
| `canvas` | `#0E0F12` | Window |
| `panel` | `#14161B` | Sidebar, link box, rows |
| `card` | `#1B1E26` | Hover and the current screen |
| `hairline` | white at 6% | Dividers and panel edges |
| `text` | `#F2F4F8` | Titles |
| `text_secondary` | `#9AA3B2` | Artists, numbers |
| `text_muted` | `#7F899B` | Notes and placeholders |
| `faint` | `#646D7E` | Icons and field edges only |
| `accent` | `#FF6B35` | Progress, the main button, the current screen, focus |
| `danger` | `#FF7A7A` | Failures, always next to words |
| `success` | `#6FBF8F` | Health dots only |

- Spacing: 4, 8, 12, 16, 24.
- Corners: covers 6, controls 8, cards 12.
- Type: Inter for words. JetBrains Mono for speeds, times and percentages, so digits don't shift while they change.
- Motion: springs from `Theme::motion`. Rune turns them off when the system asks for reduced motion.

## Layout

```text
+-------------+--------------------------------------------------+
| Sona    [<] | [site] Paste a link, playlist... [M4A][Best][Add]|
|             +--------------------------------------------------+
| | Queue   5 | 3 downloading · 1.2 MB/s total      Pause all ... |
|   Library   | +----------------------------------------------+ |
|   Playlists | | [cover] Title                                | |
|   Settings  | |         Artist  site  M4A   42% · 1.2 · 0:05 | |
|             | |         =========------------------          | |
|             | +----------------------------------------------+ |
| . yt-dlp    | | [cover] ...                                  | |
| . ffmpeg    | +----------------------------------------------+ |
+-------------+--------------------------------------------------+
```

Below 760 points wide the sidebar folds to icons. Below 640 points of content the format and quality move under the link box. The smallest window is 480 by 420.

## Components

```text
root
  sidebar          status_dot
  input            tag (site), Select (format, quality)
  banner           tool problems and their fix
  results          TrackRow
  queue            TrackRow > cover, tag, progress_bar, icon_button; empty_state > waveform
  history          TrackRow, or a grid of cover
  playlists        TrackRow > TrackRow
  settings         card, status_dot
```

The shared parts are in `crates/ui/src/components`.

## Reasons

- One accent, because progress is the thing to look at.
- The accent is orange, so dark text goes on it: white on it is too faint to read.
- Dark only: covers stand out on it, and there is no second theme to keep working.
- Rows are cards of equal size because songs in a queue are equal. Failures are the exception and grow to show their reason.
- Row buttons appear on hover or keyboard focus. Paused and failed rows always show theirs, because they wait for you.
- The queue runs active, waiting, failed, finished: what needs attention is at the top.
- The waveform is the only illustration. It is drawn from the same bars and accent as the progress line.
