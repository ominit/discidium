use rune::{Color, Cursor, El, Tx, col, row, text, text_input};

use crate::palette::{BODY, Palette, SMALL, TITLE};
use crate::state::State;
use crate::switcher::Switcher;

pub(super) fn switcher_panel(switcher: &Switcher, forwarding: bool, p: &Palette) -> El {
    let input = text_input(&switcher.query, TITLE)
        .single_line()
        .key("switcher-input")
        .label("Channel or person")
        .placeholder(
            if forwarding {
                "Where should this message go?"
            } else {
                "Where would you like to go?"
            },
            p.faint,
        )
        .color(p.text)
        .w_full()
        .padding(12.0)
        .radius(8.0)
        .fill(p.input)
        .on_edit(|s: &mut State| s.switcher_field())
        .on_input_key(|s: &mut State, event: &rune::KeyEvent, _tx: &mut Tx| {
            if event.key == rune::Key::Up {
                s.step_switcher(false);
                true
            } else if event.key == rune::Key::Down {
                s.step_switcher(true);
                true
            } else {
                s.shortcut(event)
            }
        })
        .on_submit(|s: &mut State, _tx| s.pick(None));
    let hits = switcher.hits.iter().enumerate().map(|(index, hit)| {
        let channel = hit.channel;
        row()
            .key(format!("switch-{channel}"))
            .w_full()
            .h(40.0)
            .px(12.0)
            .gap(12.0)
            .center_y()
            .radius(4.0)
            .fill(if index == switcher.selected {
                p.selected
            } else {
                Color::TRANSPARENT
            })
            .hover(p.hover)
            .cursor(Cursor::Pointer)
            .role("button")
            .label(hit.label.clone())
            .on_press(move |s: &mut State| s.pick(Some(channel)))
            .child(text(hit.label.as_str()).font(BODY).color(p.text).truncate())
            .child(
                text(hit.place.as_str())
                    .font(SMALL)
                    .color(p.faint)
                    .truncate(),
            )
    });
    col()
        .key("switcher")
        .w_full()
        .max_w(640.0)
        .self_center()
        .padding(24.0)
        .gap(8.0)
        .child(input)
        .children(hits)
        .child(
            text(if forwarding {
                "Pick a channel or person to forward to, or press Escape to cancel."
            } else {
                "Ctrl+K or Cmd+K opens this. Use the arrow keys and Enter, or Escape to close."
            })
            .font(SMALL)
            .color(p.faint),
        )
}
