use rune::{Cursor, El, KeyEvent, KeyPlatform, Tx, col, icon, row, text};

use super::{ClientScreen, Palette, SMALL, SMALL_STRONG, State, Tone, button, divider, section};
use crate::icons;
use crate::palette::{BODY, LABEL};
use crate::state::shortcuts::{Action, GROUPS, Shortcuts};

fn keycap(label: String, p: &Palette) -> El {
    row()
        .min_w(26.0)
        .h(25.0)
        .px(7.0)
        .center()
        .radius(5.0)
        .fill(p.input)
        .border_sides([1.0, 1.0, 2.0, 1.0], p.outline)
        .child(text(label).font(LABEL).color(p.heading))
}

fn binding(shortcuts: &Shortcuts, client: &ClientScreen, action: Action, p: &Palette) -> El {
    let chord = shortcuts.chord(action);
    let capture = client
        .shortcut_capture
        .as_ref()
        .filter(|c| c.id == action.id);
    let recording = capture.is_some();
    let key = format!("shortcut-{}", action.id);
    let mut control = row()
        .key(key.clone())
        .w_full()
        .min_h(42.0)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(7.0)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(format!(
            "Change {} shortcut, {}",
            action.label,
            chord.label()
        ))
        .focusable(true)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if recording {
                s.cancel_capture(action);
            } else {
                s.start_capture(action);
                tx.focus(&key, true);
            }
        })
        .on_focus_change(move |s: &mut State, focused, _tx| {
            if !focused {
                s.cancel_capture(action);
            }
        })
        .on_key_preview(move |s: &mut State, event: &KeyEvent, tx: &mut Tx| {
            s.capture_shortcut(action, event, tx)
        })
        .child(
            text(action.label)
                .font(BODY)
                .color(p.text)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .wrap(),
        );
    control = if recording {
        control
            .fill(p.chip_mine)
            .border(1.0, p.accent)
            .child(icon(&icons::KEYBOARD, 18.0).color(p.mention))
            .child(
                text("Press keys or Esc to cancel")
                    .font(SMALL_STRONG)
                    .color(p.heading),
            )
    } else {
        control.child(
            row().gap(4.0).children(
                chord
                    .keycaps_on(KeyPlatform::current())
                    .into_iter()
                    .map(|cap| keycap(cap, p)),
            ),
        )
    };
    col()
        .w_full()
        .child(control)
        .children(capture.and_then(|c| c.problem.as_ref()).map(|problem| {
            text(problem.as_str())
                .font(SMALL)
                .color(p.danger_text)
                .wrap()
                .px(10.0)
                .py(6.0)
                .role("alert")
        }))
}

pub(super) fn view(s: &State, client: &ClientScreen, p: &Palette) -> El {
    let shortcuts = &s.settings.shortcuts;
    let mut intro = row().w_full().min_h(34.0).center_y().gap(12.0).child(
        text("Select an action, then press its new shortcut.")
            .font(SMALL)
            .color(p.muted)
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .wrap(),
    );
    if shortcuts.customized() {
        if let Some(action) = s.settings.reset_conflict() {
            intro = intro.child(
                text(format!(
                    "Change Push to talk in Voice before resetting {action}."
                ))
                .font(SMALL)
                .color(p.danger_text)
                .shrink()
                .min_w(0.0)
                .wrap(),
            );
        } else {
            intro = intro.child(
                button("reset-shortcuts", "Reset all", Tone::Secondary, p).on_press(
                    |s: &mut State| {
                        s.change_settings(|settings| settings.shortcuts = Shortcuts::default())
                    },
                ),
            );
        }
    }
    let mut page = col().w_full().child(intro);
    for &(title, actions) in GROUPS {
        page = page
            .child(section(title, p).pt(14.0).pb(6.0))
            .child(divider(p))
            .children(
                actions
                    .iter()
                    .map(|&action| binding(shortcuts, client, action, p)),
            );
    }
    page
}
