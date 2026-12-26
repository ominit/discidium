use rune::{Color, Cursor, El, Icon, ScrollSpec, col, icon, row, text};

use super::controls::{dialog, icon_button, with_scroll_bar};
use crate::icons;
use crate::palette::{Palette, SMALL_STRONG, TITLE};
use crate::state::State;

pub(super) struct Window<'a> {
    pub key: &'a str,
    pub label: &'a str,
    pub title: &'a str,
}

pub(super) fn navigation(p: &Palette) -> El {
    col()
        .w(232.0)
        .h_full()
        .padding(12.0)
        .gap(2.0)
        .fill(p.sidebar)
}

pub(super) fn tab(
    key: impl Into<String>,
    label: &str,
    glyph: &'static Icon,
    selected: bool,
    p: &Palette,
) -> El {
    let ink = if selected { p.heading } else { p.muted };
    row()
        .key(key.into())
        .w_full()
        .h(36.0)
        .px(10.0)
        .gap(10.0)
        .center_y()
        .radius(8.0)
        .fill(if selected {
            p.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("tab")
        .label(label.to_owned())
        .focusable(true)
        .child(icon(glyph, 18.0).color(ink))
        .child(text(label.to_owned()).font(SMALL_STRONG).color(ink))
}

pub(super) fn view(
    window: &Window<'_>,
    navigation: El,
    content: El,
    footer: Option<El>,
    p: &Palette,
    close: impl Fn(&mut State) + Copy + 'static,
) -> El {
    let Window { key, label, title } = window;
    let heading = row()
        .w_full()
        .h(52.0)
        .pl(24.0)
        .pr(10.0)
        .center_y()
        .justify_between()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
        .child(text((*title).to_owned()).font(TITLE).color(p.heading))
        .child(
            icon_button(
                format!("close-{key}"),
                &format!("Close {}", label.to_lowercase()),
                &icons::CLOSE,
                34.0,
                p,
            )
            .on_press(close),
        );
    let body = row()
        .w_full()
        .h_full()
        .max_w(1040.0)
        .max_h(760.0)
        .clip_rounded(12.0)
        .child(navigation)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .h_full()
                .min_h(0.0)
                .fill(p.chat)
                .child(heading)
                .child(with_scroll_bar(
                    col()
                        .key(format!("{key}-page"))
                        .w_full()
                        .grow(1.0)
                        .shrink()
                        .min_h(0.0)
                        .items_center()
                        .px(24.0)
                        .py(20.0)
                        .scroll(ScrollSpec::default())
                        .child(col().w_full().max_w(720.0).child(content)),
                    p,
                ))
                .children(footer),
        );
    dialog(key, label, p, close, body)
}
