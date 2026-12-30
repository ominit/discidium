use rune::{Color, Cursor, El, ScrollSpec, Tx, col, icon, row, text, text_input};

use super::controls::dialog;
use super::sidebar::channel_icon;
use crate::images::Images;
use crate::palette::{BODY_STRONG, Palette, SMALL, TIME, TITLE};
use crate::snapshot::ChannelLook;
use crate::state::State;
use crate::state::shortcuts::SWITCHER;
use crate::switcher::{Errand, Hit, Switcher};

const ROW: f32 = 42.0;
const MOST_SHOWN: f32 = 8.0;

fn hit_row(hit: &Hit, selected: bool, images: &Images, p: &Palette) -> El {
    let target = hit.target;
    let picture = match hit.look {
        ChannelLook::Person | ChannelLook::Group => super::avatar(
            &crate::format::initials(&hit.label),
            hit.seed,
            24.0,
            hit.avatar.as_deref().and_then(|url| images.get(url)),
        ),
        look @ (ChannelLook::Text
        | ChannelLook::Announcement
        | ChannelLook::Forum
        | ChannelLook::Voice
        | ChannelLook::Category
        | ChannelLook::Thread) => row()
            .w(24.0)
            .center()
            .child(icon(channel_icon(look), 18.0).color(p.muted)),
    };
    row()
        .key(target.key())
        .w_full()
        .h(ROW)
        .px(10.0)
        .gap(12.0)
        .center_y()
        .radius(8.0)
        .fill(if selected {
            p.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("option")
        .label(hit.label.clone())
        .on_press(move |s: &mut State| s.pick(Some(target)))
        .child(picture)
        .child(
            text(hit.label.as_str())
                .font(BODY_STRONG)
                .color(p.heading)
                .truncate()
                .help_when_truncated(hit.label.clone())
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(
            text(hit.place.as_str())
                .font(SMALL)
                .color(p.faint)
                .truncate()
                .help_when_truncated(hit.place.clone()),
        )
}

pub(super) fn switcher_panel(switcher: &Switcher, s: &State, p: &Palette) -> El {
    let (label, prompt) = match switcher.errand {
        Errand::Visit => ("Find a conversation", "Where would you like to go?"),
        Errand::Forward(..) => ("Forward message", "Where should this message go?"),
        Errand::Landing => ("Choose where to start", "Where should Discidium open?"),
    };
    let input = text_input(&switcher.query, TITLE)
        .single_line()
        .key("switcher-input")
        .label("Channel or person")
        .placeholder(prompt, p.faint)
        .color(p.heading)
        .w_full()
        .padding(14.0)
        .radius(10.0)
        .fill(p.chat)
        .border(1.0, p.outline)
        .on_edit(|s: &mut State| s.switcher_field())
        .on_input_change(|s: &mut State, _tx: &mut Tx| s.switcher_changed())
        .on_input_key(|s: &mut State, event: &rune::KeyEvent, tx: &mut Tx| {
            if event.key == rune::Key::Up {
                s.step_switcher(false, tx);
                true
            } else if event.key == rune::Key::Down {
                s.step_switcher(true, tx);
                true
            } else {
                s.input_shortcut(event, tx)
            }
        })
        .on_submit(|s: &mut State, _tx| s.pick(None));
    let mut card = col()
        .w(580.0)
        .padding(16.0)
        .gap(2.0)
        .child(input.mb(8.0))
        .child(
            col()
                .key("switcher-hits")
                .w_full()
                .max_h(MOST_SHOWN * ROW)
                .shrink_by(0.0)
                .scroll(ScrollSpec::default())
                .children(switcher.hits.iter().enumerate().map(|(index, hit)| {
                    let row = hit_row(hit, index == switcher.selected, &s.images, p);
                    if switcher.errand != Errand::Visit {
                        return row;
                    }
                    let destination = match hit.target {
                        crate::switcher::Target::Channel(id) => super::Destination::Chat(id),
                        crate::switcher::Target::Person(id) => super::Destination::Friend(id),
                    };
                    super::prefetch(row, destination)
                })),
        );
    if switcher.hits.is_empty() {
        card = card.child(
            text(if switcher.query.text.trim() == "@" {
                "Type a name to find someone."
            } else {
                "Nothing by that name"
            })
            .font(SMALL)
            .color(p.muted)
            .px(10.0)
            .py(12.0),
        );
    }
    card = card.child(
        text(if switcher.errand == Errand::Visit {
            let shortcut = s.settings.shortcuts.chord(SWITCHER).label();
            format!("Start with @ to see only people. Press {shortcut} to open the quick switcher.")
        } else {
            "Start with @ to see only people.".to_owned()
        })
        .font(TIME)
        .color(p.faint)
        .px(10.0)
        .pt(10.0),
    );
    dialog(
        "switcher",
        label,
        p,
        |s: &mut State| {
            s.escape();
        },
        card,
    )
}
