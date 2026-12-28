//! Sona's own icons, drawn on a 16-point grid.

use rune::Icon;

macro_rules! icons {
    ($($name:ident = $body:literal;)*) => {$(
        pub static $name: Icon = Icon {
            name: stringify!($name),
            view: 16.0,
            body: concat!(
                r#"<g fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</g>"
            ),
        };
    )*};
}

icons! {
    QUEUE = r#"<path d="M8 2.5V9.5M5 7L8 10L11 7M3 13H13"/>"#;
    LIBRARY = r#"<path d="M3 3V13M6 3V13M9.2 3.4L12.8 12.6"/>"#;
    PLAYLISTS = r#"<path d="M2.5 4H11M2.5 7.5H8M2.5 11H6"/><circle cx="10.2" cy="11.6" r="1.7"/><path d="M11.9 11.6V6.8L13.8 7.6"/>"#;
    SETTINGS = r#"<path d="M2.5 5H8.4M12 5H13.5M2.5 11H4M7.6 11H13.5"/><circle cx="10.2" cy="5" r="1.8"/><circle cx="5.8" cy="11" r="1.8"/>"#;
    SIDEBAR = r#"<rect x="2.5" y="3" width="11" height="10" rx="2"/><path d="M6.5 3V13"/>"#;
    SEARCH = r#"<circle cx="7" cy="7" r="4"/><path d="M10 10L13.2 13.2"/>"#;
    LINK = r#"<path d="M6.8 9.2L9.2 6.8M7.2 4.8L8.6 3.4A2.8 2.8 0 0 1 12.6 7.4L11.2 8.8M8.8 11.2L7.4 12.6A2.8 2.8 0 0 1 3.4 8.6L4.8 7.2"/>"#;
    PAUSE = r#"<path d="M5.8 4V12M10.2 4V12"/>"#;
    PLAY = r#"<path d="M5.5 3.8V12.2L12.2 8Z"/>"#;
    CLEAR = r#"<path d="M3 4H13M3 8H8.5M3 12H7M10 9.5L13.5 13M13.5 9.5L10 13"/>"#;
    CLOSE = r#"<path d="M4.5 4.5L11.5 11.5M11.5 4.5L4.5 11.5"/>"#;
    RETRY = r#"<path d="M12.8 8A4.8 4.8 0 1 1 11.2 4.4M11.4 2V4.8H8.6"/>"#;
    FOLDER = r#"<path d="M2.5 12V4.2A.7.7 0 0 1 3.2 3.5H6.2L7.8 5.2H12.8A.7.7 0 0 1 13.5 5.9V12A.7.7 0 0 1 12.8 12.7H3.2A.7.7 0 0 1 2.5 12Z"/>"#;
    DOWNLOAD = r#"<path d="M8 3V10M5 7.2L8 10.2L11 7.2M3.5 13H12.5"/>"#;
    LIST = r#"<path d="M3 4.5H13M3 8H13M3 11.5H13"/>"#;
    GRID = r#"<rect x="3" y="3" width="4" height="4" rx="1"/><rect x="9" y="3" width="4" height="4" rx="1"/><rect x="3" y="9" width="4" height="4" rx="1"/><rect x="9" y="9" width="4" height="4" rx="1"/>"#;
    RIGHT = r#"<path d="M6.5 4L10.5 8L6.5 12"/>"#;
    DOWN = r#"<path d="M4 6.5L8 10.5L12 6.5"/>"#;
    NOTE = r#"<circle cx="5.2" cy="11.6" r="1.9"/><path d="M7.1 11.6V3.4L12.4 4.6"/>"#;
    YOUTUBE = r#"<rect x="1.8" y="3.8" width="12.4" height="8.4" rx="2.6"/><path d="M7 6.4V9.6L9.8 8Z" fill="currentColor"/>"#;
    SOUNDCLOUD = r#"<path d="M2.2 9.2V11.2M4.4 7.4V11.4M6.6 6V11.4M8.6 11.4V4.8A3.2 3.2 0 0 1 12 7.8A1.9 1.9 0 1 1 12.2 11.4Z"/>"#;
    BANDCAMP = r#"<path d="M5.4 4.4H13.6L10.6 11.6H2.4Z"/>"#;
    SPOTIFY = r#"<circle cx="8" cy="8" r="6"/><path d="M4.8 6.3Q8.2 5.2 11.4 6.8M5.2 8.5Q8 7.6 10.8 8.9M5.6 10.6Q8 9.9 10.1 10.9"/>"#;
}
