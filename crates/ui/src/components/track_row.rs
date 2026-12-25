use super::{ICON_BUTTON, icon_chip, tag};
use crate::source::Source;
use crate::theme::Theme;
use rune::{El, Transition, col, el, icon, row, spacer, text};

/// One song: cover, title, artist and site, with its numbers on the right.
///
/// Actions show while the pointer or the keyboard focus is on the row.
pub struct TrackRow {
    cover: El,
    title: String,
    artist: Option<String>,
    source: Source,
    tag: Option<String>,
    numbers: Option<El>,
    note: Option<El>,
    bar: Option<El>,
    actions: Vec<El>,
    slots: usize,
    keep_actions: bool,
    compact: bool,
    plain: bool,
}

impl TrackRow {
    pub fn new(cover: El, title: impl Into<String>, source: Source) -> Self {
        Self {
            cover,
            title: title.into(),
            artist: None,
            source,
            tag: None,
            numbers: None,
            note: None,
            bar: None,
            actions: Vec::new(),
            slots: 0,
            keep_actions: false,
            compact: false,
            plain: false,
        }
    }

    pub fn artist(mut self, artist: Option<String>) -> Self {
        self.artist = artist;
        self
    }

    pub fn tag(mut self, tag: impl Into<String>) -> Self {
        self.tag = Some(tag.into());
        self
    }

    /// Set in the monospace face at the right edge.
    pub fn numbers(mut self, numbers: El) -> Self {
        self.numbers = Some(numbers);
        self
    }

    /// A line of its own, such as why a download failed.
    pub fn note(mut self, note: El) -> Self {
        self.note = Some(note);
        self
    }

    pub fn bar(mut self, bar: El) -> Self {
        self.bar = Some(bar);
        self
    }

    pub fn actions(mut self, actions: Vec<El>) -> Self {
        self.actions = actions;
        self
    }

    /// Keeps room for this many icon buttons, so the numbers of all rows line up.
    pub fn action_slots(mut self, slots: usize) -> Self {
        self.slots = slots;
        self
    }

    /// Shows the actions all the time, for a row that waits for the user.
    pub fn keep_actions(mut self, keep: bool) -> Self {
        self.keep_actions = keep;
        self
    }

    /// Leaves out the site's name and the tag, for narrow windows.
    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    /// Without its own panel, for a row inside a card.
    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }

    pub fn build(self, t: &Theme) -> El {
        let title = text(self.title.clone())
            .font(t.ty.title)
            .color(t.c.text)
            .w_full()
            .truncate()
            .help_when_truncated(self.title);

        let mut about = row().w_full().h(20.0).gap(t.space.sm).center_y();
        if let Some(artist) = self.artist {
            about = about.child(
                text(artist)
                    .font(t.ty.small)
                    .color(t.c.text_secondary)
                    .truncate()
                    .shrink()
                    .min_w(0.0),
            );
        }
        if self.compact {
            about = about.child(icon(self.source.icon(), 14.0).color(t.c.text_muted));
        } else {
            about = about
                .child(icon_chip(t, self.source))
                .children(self.tag.map(|label| tag(t, &label)));
        }
        about = about.child(spacer()).children(self.numbers);

        let facts = col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(2.0)
            .child(title)
            .child(about)
            .children(self.note)
            .children(self.bar.map(|bar| el().w_full().pt(t.space.xs).child(bar)));

        let mut actions = row()
            .min_w(self.slots as f32 * (ICON_BUTTON + 2.0))
            .gap(2.0)
            .center_y()
            .justify_end()
            .children(self.actions);
        if !self.keep_actions {
            actions = actions.group_opacity(0.0, 1.0);
        }
        let line = row()
            .role("listitem")
            .w_full()
            .gap(t.space.md)
            .center_y()
            .radius(t.radius.card)
            .hover_fill(t.c.card)
            .hover_group()
            .child(self.cover)
            .child(facts)
            .child(actions);
        if self.plain {
            return line.px(t.space.sm).py(t.space.xs);
        }
        line.padding(t.space.md)
            .fill(t.c.panel)
            .border(1.0, t.c.hairline)
            .hover_border(t.c.hairline_strong)
            .transition(Transition::offset(0.0, -8.0))
    }
}
