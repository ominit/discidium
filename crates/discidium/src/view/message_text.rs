use discidium_core::model::MessageId;
use rune::{El, ScrollSpec, Tx, col, icon, row, text};

use super::controls::{
    Tone, dialog, marked_button, panel_header, radio, spinner, text_button, with_scroll_bar,
};
use crate::icons;
use crate::palette::{BODY, CODE, Palette, SMALL};
use crate::state::message_text::{LANGUAGES, Line, Page};
use crate::state::{ClientScreen, State};

fn copy(label: &str, p: &Palette) -> El {
    marked_button("text-copy", label, Some(&icons::COPY), Tone::Primary, p).on_press(
        |s: &mut State, tx: &mut Tx| {
            if let Some(open) = s.client().and_then(|client| client.message_text.as_ref()) {
                tx.copy(open.shown().to_owned());
                s.close_message_text();
            }
        },
    )
}

fn languages(client: &ClientScreen, p: &Palette) -> El {
    col()
        .w_full()
        .gap(6.0)
        .auto_fit_columns(180.0)
        .children(LANGUAGES.iter().map(|&language| {
            radio(
                format!("translate-to-{}", language.0),
                language.1,
                client.translate_to == language,
                p,
            )
            .on_press(move |s: &mut State| s.pick_language(language))
        }))
}

pub(super) fn view(client: &ClientScreen, p: &Palette) -> Option<El> {
    let open = client.message_text.as_ref()?;
    let (title, key) = match &open.page {
        Page::Source => ("Raw message".to_owned(), "source"),
        Page::Data(_) => ("Cached message data".to_owned(), "data"),
        Page::Languages => ("Translate to".to_owned(), "languages"),
    };
    let body = if matches!(open.page, Page::Languages) {
        languages(client, p)
    } else {
        text(open.shown())
            .key("message-text-value")
            .font(CODE)
            .color(p.text)
            .selectable(true)
            .wrap_anywhere()
    };
    let card = col()
        .w(520.0)
        .shrink()
        .min_h(0.0)
        .child(panel_header(
            &title,
            "text-close",
            "Close",
            p,
            State::close_message_text,
        ))
        .child(with_scroll_bar(
            col()
                .key(format!("text-scroll-{key}"))
                .w_full()
                .max_h(236.0)
                .min_h(0.0)
                .shrink()
                .padding(16.0)
                .fill(p.chat)
                .scroll(ScrollSpec::default())
                .child(body),
            p,
        ));
    let actions = row()
        .key("text-actions")
        .w_full()
        .padding(14.0)
        .gap(10.0)
        .center_y()
        .justify_between();
    let actions = match &open.page {
        Page::Source => actions
            .child(
                text_button("text-data", "View message data", p).on_press(State::show_message_data),
            )
            .child(copy("Copy raw", p)),
        Page::Data(_) => actions
            .child(if open.raw.is_empty() {
                text("Cached message JSON").font(SMALL).color(p.muted)
            } else {
                text_button("text-source", "View raw text", p)
                    .on_press(|s: &mut State| s.text_page(Page::Source))
            })
            .child(copy("Copy JSON", p)),
        Page::Languages => actions.child(
            text("Choose a language to translate this message with Google Translate.")
                .font(SMALL)
                .color(p.muted)
                .wrap(),
        ),
    };
    Some(dialog(
        "message-text",
        &title,
        p,
        State::close_message_text,
        card.child(actions),
    ))
}

pub(super) fn inline(id: MessageId, line: Line<'_>, p: &Palette) -> El {
    let mut result = col()
        .key(format!("translation-{id}"))
        .w_full()
        .gap(3.0)
        .mt(4.0);
    let mut actions = row().w_full().gap(8.0).center_y();
    match line {
        Line::Waiting => {
            actions = actions.child(spinner(14.0, p)).child(
                text("Translating…")
                    .role("status")
                    .font(SMALL)
                    .color(p.muted),
            );
        }
        Line::Failed(problem) => {
            result = result.child(
                text(problem)
                    .role("alert")
                    .font(SMALL)
                    .color(p.danger_text)
                    .wrap(),
            );
            actions = actions.child(
                text_button(format!("translation-retry-{id}"), "Try again", p)
                    .on_press(move |s: &mut State| s.translate_message(id)),
            );
        }
        Line::Translated(answer, target) => {
            result = result.child(
                row()
                    .w_full()
                    .gap(6.0)
                    .items_start()
                    .child(icon(&icons::TRANSLATE, 17.0).mt(2.0).color(p.muted))
                    .child(
                        text(answer.text.as_str())
                            .font(BODY.italic())
                            .color(p.muted)
                            .selectable(true)
                            .wrap_anywhere()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0),
                    ),
            );
            let source = answer.from.map_or_else(
                || format!("Translated to {}", target.1),
                |from| format!("Translated from {from}"),
            );
            actions = actions.child(
                text(source)
                    .font(SMALL.italic())
                    .color(p.muted)
                    .truncate()
                    .shrink()
                    .min_w(0.0),
            );
        }
    }
    result.child(
        actions.child(
            text_button(format!("translation-dismiss-{id}"), "Dismiss", p)
                .on_press(move |s: &mut State| s.dismiss_translation(id)),
        ),
    )
}
