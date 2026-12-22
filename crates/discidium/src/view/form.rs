use rune::{Color, Cursor, El, ScrollSpec, col, oklcha, row, text, text_input};

use crate::form::{Field, Form, Input};
use crate::palette::{BODY, LABEL, NAME, Palette, SMALL, TITLE};
use crate::state::State;

fn button(key: &str, label: &str, fill: Color, p: &Palette) -> El {
    row()
        .key(key.to_owned())
        .h(34.0)
        .px(14.0)
        .center()
        .radius(4.0)
        .fill(fill)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .child(text(label.to_owned()).font(NAME).color(Color::WHITE))
}

fn chip(key: String, label: &str, on: bool, p: &Palette) -> El {
    row()
        .key(key)
        .min_h(32.0)
        .px(12.0)
        .py(6.0)
        .center_y()
        .radius(4.0)
        .fill(if on { p.accent } else { p.input })
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("checkbox")
        .checked(on)
        .label(label.to_owned())
        .focusable(true)
        .child(
            text(label.to_owned())
                .font(BODY)
                .color(if on { Color::WHITE } else { p.text })
                .wrap(),
        )
}

fn input(index: usize, field: &Field, p: &Palette) -> El {
    match &field.input {
        Input::Text { multiline, .. } => {
            let mut edit = text_input(&field.edit, BODY)
                .key(format!("form-{index}"))
                .label(field.label.clone())
                .color(p.text)
                .w_full()
                .padding(10.0)
                .radius(4.0)
                .fill(p.rail)
                .on_edit(move |s: &mut State| s.form_field(index));
            edit = if *multiline {
                edit.min_h(96.0)
            } else {
                edit.single_line()
                    .on_submit(|s: &mut State, _tx| s.submit_form())
            };
            edit
        }
        Input::Toggle(value) => row()
            .gap(8.0)
            .child(
                chip(format!("form-{index}-yes"), "Yes", *value == Some(true), p)
                    .on_press(move |s: &mut State| s.toggle_form(index, true)),
            )
            .child(
                chip(format!("form-{index}-no"), "No", *value == Some(false), p)
                    .on_press(move |s: &mut State| s.toggle_form(index, false)),
            ),
        Input::Choice {
            options, chosen, ..
        } => row()
            .w_full()
            .gap(8.0)
            .flex_wrap()
            .children(options.iter().enumerate().map(|(option, (label, _))| {
                chip(
                    format!("form-{index}-{option}"),
                    label,
                    chosen.contains(&option),
                    p,
                )
                .on_press(move |s: &mut State| s.choose_form(index, option))
            })),
        Input::Unsupported => text("Discidium can't fill this in yet.")
            .font(SMALL)
            .color(p.muted),
    }
}

pub fn view(form: &Form, p: &Palette) -> El {
    let mut card = col()
        .key("form")
        .w(480.0)
        .max_h(620.0)
        .padding(20.0)
        .gap(12.0)
        .radius(8.0)
        .fill(p.chat)
        .child(text(form.title.as_str()).font(TITLE).color(p.text).wrap());
    if !form.subtitle.is_empty() {
        card = card.child(
            text(form.subtitle.as_str())
                .font(SMALL)
                .color(p.muted)
                .wrap(),
        );
    }
    let mut body = col()
        .key("form-body")
        .w_full()
        .shrink()
        .min_h(0.0)
        .gap(14.0)
        .scroll(ScrollSpec::default());
    for note in &form.notes {
        body = body.child(text(note.as_str()).font(BODY).color(p.text).wrap());
    }
    for (index, field) in form.fields.iter().enumerate() {
        let mut block = col().w_full().gap(6.0);
        if !field.label.is_empty() {
            let label = if field.required {
                format!("{} (required)", field.label)
            } else {
                field.label.clone()
            };
            block = block.child(text(label).font(LABEL).color(p.text).wrap());
        }
        if !field.hint.is_empty() {
            block = block.child(text(field.hint.as_str()).font(SMALL).color(p.muted).wrap());
        }
        body = body.child(block.child(input(index, field, p)));
    }
    card = card.child(body);
    if let Some(error) = &form.error {
        card = card.child(
            text(error.as_str())
                .key("form-error")
                .font(SMALL)
                .color(p.danger)
                .wrap(),
        );
    }
    card = card.child(
        row()
            .w_full()
            .gap(8.0)
            .justify_end()
            .child(
                button("form-cancel", "Cancel", p.sidebar, p)
                    .on_press(|s: &mut State| s.close_form()),
            )
            .child(
                button("form-submit", form.action, p.accent, p)
                    .on_press(|s: &mut State| s.submit_form()),
            ),
    );
    col()
        .key("form-overlay")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .fill(oklcha(0.1, 0.0, 0.0, 0.7))
        .role("dialog")
        .label(form.title.clone())
        .modal(true, |s: &mut State| s.close_form())
        .child(card)
}
