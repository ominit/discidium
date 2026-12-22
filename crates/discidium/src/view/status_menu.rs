use discidium_core::model::Status;
use rune::{Align, El, Side, TextEdit, col, row, text, text_input};

use super::controls::{icon_button, menu, menu_divider, menu_item, status_dot};
use crate::icons;
use crate::palette::{Palette, SMALL};
use crate::state::{ClientScreen, State};

fn custom_status(field: &TextEdit, p: &Palette) -> El {
    row()
        .w_full()
        .h(36.0)
        .pl(10.0)
        .pr(4.0)
        .gap(4.0)
        .center_y()
        .radius(8.0)
        .fill(p.input)
        .child(
            text_input(field, SMALL)
                .single_line()
                .key("custom-status")
                .label("Custom status")
                .placeholder("Set a custom status", p.faint)
                .color(p.text)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .on_edit(|s: &mut State| s.status_field())
                .on_submit(|s: &mut State, _tx| s.save_custom_status(false)),
        )
        .child(
            icon_button("save-status", "Save", &icons::CHECK, 28.0, p)
                .on_press(|s: &mut State| s.save_custom_status(false)),
        )
        .child(
            icon_button(
                "clear-status",
                "Clear custom status",
                &icons::CLOSE,
                28.0,
                p,
            )
            .on_press(|s: &mut State| s.save_custom_status(true)),
        )
}

pub(super) fn view(s: &State, client: &ClientScreen, p: &Palette) -> El {
    let mut panel = menu("status-menu", p)
        .w(280.0)
        .label("Status")
        .anchored("user-panel", Side::Top, Align::Start, 8.0)
        .modal(true, |s: &mut State| s.close_status_menu())
        .child(custom_status(&client.status_field, p))
        .child(menu_divider(p));
    if s.dnd_idle.settings().enabled {
        panel = panel.child(
            text("The \"Do not disturb, idle when away\" plugin is choosing your status.")
                .font(SMALL)
                .color(p.muted)
                .wrap()
                .px(10.0)
                .py(6.0),
        );
    } else {
        let current = client.session.presence().status;
        for (status, hint) in [
            (Status::Online, None),
            (Status::Idle, None),
            (Status::Dnd, Some("No desktop notifications")),
            (Status::Invisible, Some("You'll look offline")),
        ] {
            let label = crate::format::status_label(status);
            let mut names = col()
                .grow(1.0)
                .child(text(label).font(crate::palette::SMALL_STRONG).color(p.text));
            if let Some(hint) = hint {
                names = names.child(text(hint).font(crate::palette::TIME).color(p.faint));
            }
            let mut entry = row()
                .key(format!("status-{label}"))
                .w_full()
                .min_h(36.0)
                .py(6.0)
                .px(8.0)
                .gap(8.0)
                .center_y()
                .radius(6.0)
                .hover(p.selected)
                .cursor(rune::Cursor::Pointer)
                .role("menuitemradio")
                .label(label)
                .checked(status == current)
                .focusable(true)
                .on_press(move |s: &mut State| s.set_status(status))
                .child(status_dot(status, 10.0, p.popover, p))
                .child(names);
            if status == current {
                entry = entry.child(rune::icon(&icons::CHECK, 16.0).color(p.heading));
            }
            panel = panel.child(entry);
        }
    }
    panel = panel.child(menu_divider(p));
    for (index, other) in s.other_accounts().enumerate() {
        let name = other.session.cache().me().map_or_else(
            || "another account".to_owned(),
            |me| me.display_name().to_owned(),
        );
        panel = panel.child(
            menu_item(
                format!("account-{index}"),
                &format!("Switch to {name}"),
                Some(&icons::PERSON),
                false,
                p,
            )
            .on_press(move |s: &mut State| s.switch_account(index)),
        );
    }
    panel.child(
        menu_item(
            "add-account",
            "Add an account",
            Some(&icons::ADD_PERSON),
            false,
            p,
        )
        .on_press(|s: &mut State| s.add_account()),
    )
}
