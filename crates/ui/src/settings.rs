//! The settings screen.

use crate::{Screen, Ui};
use rune::{El, FileDialogOptions, ScrollSpec, TextEdit, Tx, col, row, text};
use rune_kit::{
    Button, ButtonVariant, Collapsible, Field, Kit, Select, SelectAppearance, TextInput,
};
use sona_core::{FormatPreset, Quality, SearchSite};
use std::path::{Path, PathBuf};

const SITES: [(SearchSite, &str); 2] = [
    (SearchSite::YouTube, "YouTube"),
    (SearchSite::SoundCloud, "SoundCloud"),
];
const TOOLS: &str = "settings-tools";

/// `layer` takes anything that floats above the window, such as open drop-down lists.
pub fn view(s: &Ui, k: &Kit, layer: &mut Vec<El>) -> El {
    let form = col()
        .w_full()
        .max_w(560.0)
        .gap(20.0)
        .child(folder(s, k))
        .child(template(s, k))
        .child(format(s, k, layer))
        .child(quality(s, k, layer))
        .child(site(s, k, layer))
        .child(at_once(s, k, layer))
        .child(proxy(s, k))
        .child(tools(s, k));

    col()
        .key("settings")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .on_escape(|s: &mut Ui, _: &mut Tx| cancel(s))
        .child(
            col()
                .key("settings-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .px(20.0)
                .py(16.0)
                .child(form),
        )
        .child(footer(s, k))
}

fn cancel(s: &mut Ui) {
    s.draft_error = None;
    s.open_menu = None;
    s.screen = Screen::Queue;
}

fn footer(s: &Ui, k: &Kit) -> El {
    let error = match &s.draft_error {
        Some(error) => text(error.clone())
            .key("settings-error")
            .role("alert")
            .color(k.c.danger.fg)
            .wrap(),
        None => text(""),
    };
    row()
        .key("settings-footer")
        .w_full()
        .px(20.0)
        .py(12.0)
        .gap(8.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_muted)
        .child(error.font(k.ty.ui).grow(1.0).shrink().min_w(0.0))
        .child(
            Button::new("Cancel")
                .on_press(cancel)
                .build(k)
                .key("settings-cancel"),
        )
        .child(
            Button::new("Save")
                .variant(ButtonVariant::Contrast)
                .on_press(|s: &mut Ui| s.save_settings())
                .build(k)
                .key("settings-save"),
        )
}

fn folder(s: &Ui, k: &Kit) -> El {
    let input = TextInput::new(&s.draft_folder)
        .label("Download folder")
        .width(None)
        .on_edit(|s: &mut Ui| &mut s.draft_folder)
        .build(k)
        .key("settings-folder");
    let choose = Button::new("Choose folder")
        .on_press(|s: &mut Ui, tx: &mut Tx| {
            let options = FileDialogOptions {
                title: "Choose the download folder".into(),
                directory: Some(PathBuf::from(s.draft_folder.text.trim()))
                    .filter(|p| p.is_absolute()),
                ..Default::default()
            };
            tx.open_folder(options, |s: &mut Ui, answer, _| match answer {
                Ok(Some(path)) => s.draft_folder = TextEdit::new(path.to_string_lossy()),
                Ok(None) => {}
                Err(_) => {
                    s.draft_error =
                        Some("Couldn't open the folder picker. Type the folder instead.".into())
                }
            });
        })
        .build(k)
        .key("settings-choose-folder");
    Field::new()
        .label("Download folder")
        .control(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(input.grow(1.0).shrink().min_w(0.0))
                .child(choose),
        )
        .build(k)
}

fn template(s: &Ui, k: &Kit) -> El {
    let template = s.draft_template.text.trim();
    let hint = match example(template, s.draft.format) {
        Ok(path) => format!(
            "Example: {}",
            Path::new(s.draft_folder.text.trim()).join(path).display()
        ),
        Err(problem) => problem,
    };
    let note = |key: &str, words: String| {
        text(words)
            .key(key)
            .w_full()
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap_anywhere()
    };
    let field = Field::new()
        .label("File name")
        .control(
            TextInput::new(&s.draft_template)
                .label("File name")
                .width(None)
                .on_edit(|s: &mut Ui| &mut s.draft_template)
                .build(k)
                .key("settings-template"),
        )
        .build(k);
    col()
        .w_full()
        .gap(6.0)
        .child(field)
        .child(note("settings-example", hint))
        .child(note(
            "settings-fields",
            "You can use {artist}, {album}, {track}, {title}, {id}, {site} and {ext}.".into(),
        ))
}

/// Where a sample song would be saved, or what is wrong with the template.
#[cfg(not(test))]
fn example(template: &str, format: FormatPreset) -> Result<PathBuf, String> {
    let song = sona_core::MediaMetadata {
        id: "abc123".into(),
        title: Some("Night Drive".into()),
        artist: Some("The Lanterns".into()),
        album: Some("City Lights".into()),
        track: Some(3),
        site: "YouTube".into(),
        ..Default::default()
    };
    sona_core::naming::check(template).map_err(|e| e.to_string())?;
    Ok(sona_core::naming::render(
        template,
        &song,
        format.extension(),
    ))
}

#[cfg(test)]
fn example(template: &str, format: FormatPreset) -> Result<PathBuf, String> {
    Ok(template.replace("{ext}", format.extension()).into())
}

fn format(s: &Ui, k: &Kit, layer: &mut Vec<El>) -> El {
    let options = FormatPreset::ALL.map(|f| (f, f.label().to_owned()));
    let menu = select(
        s,
        "settings-format",
        "Format",
        options,
        s.draft.format,
        |s, format| s.draft.format = format,
    );
    Field::new()
        .label("Format")
        .control(menu.build(k, layer))
        .build(k)
}

fn quality(s: &Ui, k: &Kit, layer: &mut Vec<El>) -> El {
    let options = Quality::ALL.map(|q| (q, q.label().to_owned()));
    let used = s.draft.format.has_quality();
    let menu = select(
        s,
        "settings-quality",
        "Quality",
        options,
        s.draft.quality,
        |s, quality| s.draft.quality = quality,
    )
    .disabled(!used);
    let field = Field::new().label("Quality").control(menu.build(k, layer));
    if used {
        field
    } else {
        field.suffix("Only M4A, MP3 and Opus have a quality setting.")
    }
    .build(k)
}

fn site(s: &Ui, k: &Kit, layer: &mut Vec<El>) -> El {
    let options = SITES.map(|(site, name)| (site, name.to_owned()));
    let menu = select(
        s,
        "settings-site",
        "Search on",
        options,
        s.draft.search_site,
        |s, site| s.draft.search_site = site,
    );
    Field::new()
        .label("Search on")
        .control(menu.build(k, layer))
        .build(k)
}

fn at_once(s: &Ui, k: &Kit, layer: &mut Vec<El>) -> El {
    let options: [_; 8] = std::array::from_fn(|i| (i + 1, (i + 1).to_string()));
    let menu = select(
        s,
        "settings-at-once",
        "Downloads at once",
        options,
        s.draft.max_downloads,
        |s, count| s.draft.max_downloads = count,
    );
    Field::new()
        .label("Downloads at once")
        .control(menu.build(k, layer))
        .build(k)
}

fn select<T: Copy + PartialEq + 'static, const N: usize>(
    s: &Ui,
    key: &'static str,
    label: &str,
    options: [(T, String); N],
    current: T,
    choose: fn(&mut Ui, T),
) -> Select {
    let names = options.each_ref().map(|(_, name)| name.as_str());
    Select::new(key, &names)
        .label(label)
        .appearance(SelectAppearance::Field)
        .match_trigger_width()
        .current(
            options
                .iter()
                .find(|(value, _)| *value == current)
                .map(|(_, name)| name.as_str()),
        )
        .open(s.open_menu == Some(key))
        .on_toggle(move |s: &mut Ui| toggle(s, key))
        .on_close(|s: &mut Ui| s.open_menu = None)
        .on_choose(move |s: &mut Ui, picked: &str, _: &mut Tx| {
            if let Some((value, _)) = options.iter().find(|(_, name)| name == picked) {
                choose(s, *value);
            }
            s.open_menu = None;
        })
}

fn toggle(s: &mut Ui, key: &'static str) {
    s.open_menu = if s.open_menu == Some(key) {
        None
    } else {
        Some(key)
    };
}

fn proxy(s: &Ui, k: &Kit) -> El {
    Field::new()
        .label("Proxy")
        .control(
            TextInput::new(&s.draft_proxy)
                .label("Proxy")
                .placeholder("socks5://127.0.0.1:1080")
                .width(None)
                .on_edit(|s: &mut Ui| &mut s.draft_proxy)
                .build(k)
                .key("settings-proxy"),
        )
        .suffix("Leave empty to connect directly.")
        .build(k)
}

fn tools(s: &Ui, k: &Kit) -> El {
    let part = Collapsible::new("Use my own yt-dlp and ffmpeg", s.open_menu == Some(TOOLS))
        .key(TOOLS)
        .on_toggle(|s: &mut Ui| toggle(s, TOOLS))
        .child(
            col()
                .w_full()
                .gap(16.0)
                .py(12.0)
                .child(tool(k, "yt-dlp", &s.draft.ytdlp_path, |s| {
                    &mut s.draft.ytdlp_path
                }))
                .child(tool(k, "ffmpeg", &s.draft.ffmpeg_path, |s| {
                    &mut s.draft.ffmpeg_path
                })),
        );
    part.build(k)
}

fn tool(
    k: &Kit,
    name: &'static str,
    path: &Option<PathBuf>,
    slot: fn(&mut Ui) -> &mut Option<PathBuf>,
) -> El {
    let shown = path
        .as_ref()
        .map_or("Using Sona's copy".into(), |p| p.display().to_string());
    let choose = Button::new("Choose file")
        .help(format!("Choose the {name} file"))
        .on_press(move |_: &mut Ui, tx: &mut Tx| {
            let options = FileDialogOptions {
                title: format!("Choose the {name} file"),
                ..Default::default()
            };
            tx.open_file(options, move |s: &mut Ui, answer, _| match answer {
                Ok(Some(path)) => *slot(s) = Some(path),
                Ok(None) => {}
                Err(_) => {
                    s.draft_error = Some(format!(
                        "Couldn't open the file picker. Set the {name} path in config.toml instead."
                    ))
                }
            });
        })
        .build(k)
        .key(format!("settings-{name}-choose"));
    let mut buttons = row().gap(8.0).child(choose);
    if path.is_some() {
        buttons = buttons.child(
            Button::new("Use Sona's copy")
                .help(format!("Use Sona's copy of {name}"))
                .on_press(move |s: &mut Ui| *slot(s) = None)
                .build(k)
                .key(format!("settings-{name}-clear")),
        );
    }
    let path = text(shown)
        .key(format!("settings-{name}-path"))
        .w_full()
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap_anywhere();
    Field::new()
        .label(name)
        .control(col().w_full().gap(8.0).child(path).child(buttons))
        .build(k)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, FileDialogKind, Key, KeyEvent, Mods, Runtime};
    use sona_core::Config;

    fn config() -> Config {
        Config {
            output_dir: "music".into(),
            template: "{artist}/{title}.{ext}".into(),
            format: FormatPreset::M4a,
            quality: Quality::Best,
            search_site: SearchSite::YouTube,
            max_downloads: 3,
            proxy: String::new(),
            ytdlp_path: None,
            ffmpeg_path: None,
        }
    }

    fn window(s: &Ui, _: &mut Cx<Ui>) -> El {
        let k = Kit::neutral(true);
        let mut layer = Vec::new();
        let body = match s.screen {
            Screen::Settings => view(s, &k, &mut layer),
            _ => text("queue").key("queue"),
        };
        col().w_full().h_full().child(body).children(layer)
    }

    fn open(size: (f32, f32)) -> Runtime<Ui> {
        let mut ui = Ui::new(config(), |_| {});
        ui.screen = Screen::Settings;
        ui.draft_folder = TextEdit::new("music");
        ui.draft_template = TextEdit::new("{artist}/{title}.{ext}");
        let mut rt = Runtime::new(ui, window, size, Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    fn settle(rt: &mut Runtime<Ui>) {
        for _ in 0..40 {
            rt.frame(1.0 / 60.0);
        }
    }

    /// The middle of the element, if the window shows all of it.
    fn shown(rt: &Runtime<Ui>, key: &str) -> Option<[f32; 2]> {
        let e = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))?;
        let ([x, y, w, h], [_, _, vw, vh]) = (e.rect, e.visible);
        (vw >= w - 0.5 && vh >= h - 0.5).then_some([x + w / 2.0, y + h / 2.0])
    }

    fn press(rt: &mut Runtime<Ui>, key: &str) {
        let [x, y] = shown(rt, key).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }

    fn escape(rt: &mut Runtime<Ui>) {
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        settle(rt);
    }

    fn words(rt: &Runtime<Ui>, key: &str) -> String {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .and_then(|e| e.text)
            .unwrap()
    }

    #[test]
    fn escape_and_cancel_leave_without_saving() {
        let mut rt = open((480.0, 420.0));
        escape(&mut rt);
        assert_eq!(rt.state.screen, Screen::Queue);

        let mut rt = open((480.0, 420.0));
        press(&mut rt, "settings-folder");
        escape(&mut rt);
        assert_eq!(rt.state.screen, Screen::Queue);

        let mut rt = open((480.0, 420.0));
        press(&mut rt, "settings-cancel");
        assert_eq!(rt.state.screen, Screen::Queue);
    }

    #[test]
    fn a_choice_changes_only_the_draft_and_escape_closes_the_list_first() {
        let mut rt = open((640.0, 900.0));
        press(&mut rt, "settings-format-trigger");
        assert_eq!(rt.state.open_menu, Some("settings-format"));
        escape(&mut rt);
        assert_eq!(
            (rt.state.open_menu, rt.state.screen),
            (None, Screen::Settings)
        );

        press(&mut rt, "settings-format-trigger");
        rt.click_by_role("option", "FLAC");
        settle(&mut rt);
        assert_eq!(rt.state.draft.format, FormatPreset::Flac);
        assert_eq!(rt.state.config.format, FormatPreset::M4a);
        assert!(words(&rt, "settings-example").ends_with(".flac"));

        press(&mut rt, "settings-at-once-trigger");
        rt.click_by_role("option", "5");
        settle(&mut rt);
        assert_eq!(rt.state.draft.max_downloads, 5);
    }

    #[test]
    fn folder_dialog_fills_the_box_and_a_refusal_says_what_to_do() {
        let mut rt = open((480.0, 420.0));
        press(&mut rt, "settings-choose-folder");
        assert_eq!(
            rt.file_dialog().map(|(kind, _)| kind),
            Some(FileDialogKind::Folder)
        );
        rt.resolve_file_dialog(Some("picked".into())).unwrap();
        settle(&mut rt);
        assert_eq!(rt.state.draft_folder.text, "picked");

        press(&mut rt, "settings-choose-folder");
        rt.refuse_file_dialog("no dialogs here");
        settle(&mut rt);
        assert!(words(&rt, "settings-error").contains("Type the folder"));
    }

    #[test]
    fn own_tools_can_be_picked_and_cleared() {
        let mut rt = open((640.0, 1000.0));
        assert!(rt.find("settings-yt-dlp-choose").is_none());
        press(&mut rt, "settings-tools-trigger");
        press(&mut rt, "settings-yt-dlp-choose");
        rt.resolve_file_dialog(Some("own/yt-dlp".into())).unwrap();
        settle(&mut rt);
        assert_eq!(rt.state.draft.ytdlp_path, Some("own/yt-dlp".into()));
        assert_eq!(rt.state.draft.ffmpeg_path, None);
        press(&mut rt, "settings-yt-dlp-clear");
        assert_eq!(rt.state.draft.ytdlp_path, None);
    }

    #[test]
    fn save_stays_in_view_at_the_smallest_window_and_nothing_overflows() {
        let mut rt = open((480.0, 420.0));
        rt.update(|s, _| {
            s.open_menu = Some(TOOLS);
            s.draft_folder = TextEdit::new("a_very_long_folder_name".repeat(12));
            s.draft.ytdlp_path = Some("another_long_folder_name".repeat(12).into());
            s.draft_error = Some(
                "The file name must contain {title} or {id}. Add one of them and save again."
                    .into(),
            );
        });
        settle(&mut rt);
        assert!(shown(&rt, "settings-save").is_some());
        assert!(shown(&rt, "settings-cancel").is_some());
        for e in rt.elements() {
            let [x, _, w, _] = e.rect;
            let inside_text_box = e.single_line_scroll != 0.0 || e.role == "textbox";
            assert!(
                inside_text_box || (x >= -0.5 && x + w <= 480.5),
                "{:?} {:?}",
                e.path,
                e.rect
            );
        }
    }
}
