use discidium_plugin::{Kind, Setting, Values};
use rune::{El, Tx, col, el, row, text, text_input};
use serde_json::Value;

use super::super::controls::{
    Tone, button, divider, icon_button, note, section, strong, switch, text_button,
};
use crate::icons;
use crate::palette::{CODE, Palette, SMALL, TIME};
use crate::plugins::{Broken, Entry, ON_HOLD, folder_of};
use crate::state::{ClientScreen, State};

fn card() -> El {
    col()
        .w_full()
        .min_w(0.0)
        .min_h(112.0)
        .padding(16.0)
        .gap(8.0)
        .radius(10.0)
}

fn labelled(label: &str, control: El, p: &Palette) -> El {
    row()
        .w_full()
        .min_h(34.0)
        .gap(12.0)
        .center_y()
        .child(
            text(label.to_owned())
                .font(SMALL)
                .color(p.text)
                .wrap()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(control)
}

fn setting(s: &State, entry: &Entry, setting: &Setting, values: &Values, p: &Palette) -> El {
    let key = format!("{}-{}", entry.id, setting.key);
    let (id, name, label) = (entry.id.clone(), setting.key.clone(), &setting.label);
    match &setting.kind {
        Kind::Toggle { .. } => {
            let on = values.is_on(&name);
            let control = switch(&key, label, on, p, move |s: &mut State| {
                s.set_plugin_value(&id, &name, Value::Bool(!on));
            });
            labelled(label, control, p)
        }
        Kind::Choice { options, .. } => {
            let current = options
                .iter()
                .position(|option| option.value == values.text(&name));
            let shown = current.and_then(|current| options.get(current));
            let next = current
                .and_then(|current| options.get(current + 1))
                .or_else(|| options.first())
                .map(|next| next.value.clone())
                .unwrap_or_default();
            let value = shown
                .map(|option| option.label.as_str())
                .unwrap_or_default();
            let control = button(key, value, Tone::Secondary, p)
                .label(format!("{label}: {value}"))
                .on_press(move |s: &mut State| {
                    s.set_plugin_value(&id, &name, Value::String(next.clone()));
                });
            labelled(label, control, p)
        }
        Kind::Text { placeholder, .. } => {
            let Some(field) = s.plugins.field(&id, &name) else {
                return el();
            };
            let changed = (id.clone(), name.clone());
            col()
                .w_full()
                .gap(6.0)
                .child(text(label.clone()).font(SMALL).color(p.text).wrap())
                .child(
                    row()
                        .w_full()
                        .h(34.0)
                        .px(10.0)
                        .center_y()
                        .radius(8.0)
                        .fill(p.input)
                        .border(1.0, p.separator)
                        .child(
                            text_input(field, SMALL)
                                .single_line()
                                .key(key)
                                .label(label.clone())
                                .placeholder(placeholder.clone(), p.faint)
                                .color(p.text)
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .on_edit(move |s: &mut State| s.plugins.field_mut(&id, &name))
                                .on_input_change(move |s: &mut State, _tx: &mut Tx| {
                                    s.plugin_field_changed(&changed.0, &changed.1);
                                }),
                        ),
                )
        }
    }
}

fn byline(entry: &Entry) -> Option<String> {
    let about = entry.plugin.about();
    match (&about.version, &about.author) {
        (Some(version), Some(author)) => Some(format!("{version} by {author}")),
        (Some(version), None) => Some(version.clone()),
        (None, Some(author)) => Some(format!("By {author}")),
        (None, None) => None,
    }
}

fn reach(entry: &Entry) -> String {
    let reach: Vec<String> = entry
        .plugin
        .about()
        .reach
        .iter()
        .map(ToString::to_string)
        .collect();
    match reach.as_slice() {
        [] => "Can't see your messages or change what you send.".to_owned(),
        [only] => format!("Can {only}."),
        [most @ .., last] => format!("Can {} and {last}.", most.join(", ")),
    }
}

fn explained(problem: &str, p: &Palette) -> El {
    let problem = problem.trim_end();
    if !problem.contains('\n') {
        return text(problem.to_owned())
            .font(SMALL)
            .color(p.danger_text)
            .wrap_anywhere();
    }
    col()
        .w_full()
        .min_w(0.0)
        .padding(10.0)
        .radius(8.0)
        .fill(p.input)
        .scroll_x()
        .child(
            text(problem.to_owned())
                .font(CODE)
                .color(p.danger_text)
                .selectable(true),
        )
}

fn plugin(s: &State, client: &ClientScreen, entry: &Entry, p: &Palette) -> El {
    let about = entry.plugin.about();
    let saved = s.settings.plugins.get(&entry.id);
    let on = saved.is_some_and(|saved| saved.on);
    let id = entry.id.clone();
    let gear = (!about.settings.is_empty() || entry.can_hold()).then(|| {
        let id = entry.id.clone();
        icon_button(
            format!("{id}-options"),
            "Plugin settings",
            &icons::SETTINGS,
            28.0,
            p,
        )
        .on_press(move |s: &mut State| s.toggle_plugin_options(&id))
    });
    let mut card = card()
        .fill(p.card)
        .border(1.0, p.separator)
        .child(
            row()
                .w_full()
                .min_h(28.0)
                .gap(8.0)
                .center_y()
                .child(strong(&about.name, p).wrap().grow(1.0).shrink().min_w(0.0))
                .children(gear)
                .child(switch(
                    &entry.id,
                    &about.name,
                    on,
                    p,
                    move |s: &mut State| s.toggle_plugin(&id),
                )),
        )
        .children(byline(entry).map(|line| text(line).font(TIME).color(p.faint)))
        .child(note(&about.description, p))
        .child(text(reach(entry)).font(TIME).color(p.faint).wrap());
    if let Some(problem) = &entry.problem {
        card = card.child(explained(problem, p).key(format!("{}-problem", entry.id)));
    }
    if s.plugins.holds(&entry.id) {
        card = card.child(note(ON_HOLD, p));
    }
    if entry.stopped {
        let id = entry.id.clone();
        card = card.child(
            row().child(
                text_button(format!("{id}-again"), "Start again", p)
                    .on_press(move |s: &mut State| s.start_plugin_again(&id)),
            ),
        );
    }
    if client.open_plugin.as_ref() == Some(&entry.id) {
        let empty = std::collections::BTreeMap::new();
        let values = about.values(saved.map_or(&empty, |saved| &saved.values));
        card = card.child(divider(p)).children(
            about
                .settings
                .iter()
                .map(|item| setting(s, entry, item, &values, p)),
        );
        if entry.can_hold() {
            let id = entry.id.clone();
            let label = "Hold my messages if this plugin stops";
            let hold = saved.is_some_and(|saved| saved.hold);
            let control = switch(
                &format!("{id}-hold"),
                label,
                hold,
                p,
                move |s: &mut State| s.toggle_plugin_hold(&id),
            );
            card = card.child(labelled(label, control, p));
        }
    }
    card
}

fn broken(s: &State, broken: &Broken, p: &Palette) -> El {
    let name = folder_of(&broken.id);
    let on = s
        .settings
        .plugins
        .get(&broken.id)
        .is_some_and(|saved| saved.on);
    let turn_off = on.then(|| {
        let id = broken.id.clone();
        switch(&broken.id, name, on, p, move |s: &mut State| {
            s.toggle_plugin(&id);
        })
    });
    card()
        .fill(p.card)
        .border(1.0, p.separator)
        .child(
            row()
                .w_full()
                .min_h(28.0)
                .gap(8.0)
                .center_y()
                .child(
                    strong(name, p)
                        .wrap_anywhere()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                )
                .children(turn_off),
        )
        .child(explained(&broken.problem, p))
        .children(s.plugins.holds(&broken.id).then(|| note(ON_HOLD, p)))
}

fn grid(cards: Vec<El>) -> El {
    col()
        .w_full()
        .gap(12.0)
        .auto_fit_columns(300.0)
        .children(cards)
}

pub(super) fn view(s: &State, client: &ClientScreen, p: &Palette) -> El {
    let (outside, built_in): (Vec<_>, Vec<_>) = s
        .plugins
        .entries()
        .iter()
        .partition(|entry| entry.is_outside());
    let cards = |entries: Vec<&Entry>| -> Vec<El> {
        entries
            .into_iter()
            .map(|entry| plugin(s, client, entry, p))
            .collect()
    };
    let mut page = col().w_full().gap(12.0).child(grid(cards(built_in)));
    if s.plugins.folder().is_none() {
        return page;
    }
    let mut yours = cards(outside);
    yours.extend(s.plugins.broken().iter().map(|item| broken(s, item, p)));
    page = page.child(
        row()
            .w_full()
            .pt(12.0)
            .gap(12.0)
            .center_y()
            .child(section("From your plugins folder", p).grow(1.0))
            .child(
                button("plugins-folder", "Open plugins folder", Tone::Secondary, p)
                    .on_press(|s: &mut State, tx: &mut Tx| s.open_plugins_folder(tx)),
            ),
    );
    page.child(if yours.is_empty() {
        note(
            "Put a plugin's folder in your plugins folder and it shows up here. These plugins are written by other people, so each one lists what it can reach.",
            p,
        )
    } else {
        grid(yours)
    })
}
