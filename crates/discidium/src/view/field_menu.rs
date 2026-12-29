use rune::{Align, El, PopupEntry, PopupItem, ScrollSpec, Side, Tx, col, el};

use super::controls::{menu, menu_divider, menu_item, with_scroll_bar};
use crate::icons;
use crate::palette::Palette;
use crate::state::State;
use crate::state::field_menu::LEARN;

const SPOT: &str = "field-menu-spot";

fn entry(item: &PopupItem, p: &Palette) -> El {
    let (label, glyph) = match item.id.as_str() {
        LEARN => ("Add to dictionary", Some(&icons::PLUS)),
        "no-guesses" => ("No suggestions", None),
        "select-all" => ("Select all", None),
        "spellcheck" => ("Check spelling", item.checked.then_some(&icons::CHECK)),
        _ => (item.title.as_str(), None),
    };
    let entry = menu_item(format!("field-{}", item.id), label, glyph, false, p);
    if !item.enabled {
        return entry.disabled(true).opacity(0.5);
    }
    let id = item.id.clone();
    entry.on_press(move |s: &mut State, tx: &mut Tx| s.pick_in_field_menu(&id, tx))
}

pub(super) fn view(s: &State, p: &Palette) -> Vec<El> {
    let Some(request) = &s.field_menu.open else {
        return Vec::new();
    };
    let at = request.point();
    let entries = request
        .menu()
        .entries()
        .iter()
        .filter_map(|shown| match shown {
            PopupEntry::Item(item) => Some(entry(item, p)),
            PopupEntry::Separator => Some(menu_divider(p)),
            PopupEntry::Submenu { .. } | _ => None,
        });
    vec![
        el().key(SPOT).size(1.0, 1.0).absolute(at.x, at.y),
        menu("field-menu", p)
            .label("Message box")
            .modal(true, State::close_field_menu)
            .modal_secondary_repost(true)
            .child(with_scroll_bar(
                col()
                    .key("field-menu-items")
                    .w_full()
                    .shrink()
                    .min_h(0.0)
                    .gap(2.0)
                    .scroll(ScrollSpec::default())
                    .children(entries),
                p,
            ))
            .anchored_fit(SPOT, Side::Bottom, Align::Start, 4.0),
    ]
}
