use discidium_core::model::MessageId;
use rune::{Color, Cursor, El, Tx, col, el, icon, row, text};

use super::controls::open_url;
use super::message::{embed_text, media};
use crate::icons;
use crate::images::Images;
use crate::palette::{BODY, NAME, Palette, SMALL};
use crate::snapshot::{ButtonItem, ButtonTarget, ButtonTone, ComponentItem, PollItem};
use crate::state::State;

const POLL_WIDTH: f32 = 440.0;
const POLL_PADDING: f32 = 16.0;

pub(super) fn poll_card(id: MessageId, poll: &PollItem, p: &Palette) -> El {
    let inner = POLL_WIDTH - 2.0 * POLL_PADDING;
    let mut card = col()
        .key(format!("poll-{id}"))
        .w(POLL_WIDTH)
        .padding(POLL_PADDING)
        .gap(10.0)
        .radius(8.0)
        .fill(p.card)
        .child(
            text(poll.question.as_str())
                .font(NAME)
                .color(p.text)
                .wrap_anywhere(),
        );
    for answer in &poll.answers {
        let choice = answer.id;
        let filled = inner * f32::from(answer.percent) / 100.0;
        let color = if answer.mine { p.accent } else { p.faint };
        let mut line = col()
            .key(format!("answer-{id}-{choice}"))
            .w_full()
            .gap(4.0)
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .justify_between()
                    .child(
                        text(answer.label.as_str())
                            .font(BODY)
                            .color(p.text)
                            .wrap_anywhere()
                            .shrink(),
                    )
                    .child(
                        text(format!("{} ({}%)", answer.count, answer.percent))
                            .font(SMALL)
                            .color(p.muted),
                    ),
            )
            .child(
                el().w_full()
                    .h(6.0)
                    .radius(3.0)
                    .fill(p.selected)
                    .child(el().w(filled).h(6.0).radius(3.0).fill(color)),
            );
        if poll.open {
            line = line
                .cursor(Cursor::Pointer)
                .role("checkbox")
                .label(answer.label.clone())
                .checked(answer.mine)
                .focusable(true)
                .on_press(move |s: &mut State| s.vote(id, choice));
        }
        card = card.child(line);
    }
    card.child(
        text(poll.footer.as_str())
            .font(SMALL)
            .color(p.faint)
            .wrap_anywhere(),
    )
}

pub(super) fn component(id: MessageId, item: &ComponentItem, images: &Images, p: &Palette) -> El {
    match item {
        ComponentItem::Text(rendered) => embed_text(rendered, BODY, images, p),
        ComponentItem::Media(previews) => row().gap(4.0).flex_wrap().children(
            previews
                .iter()
                .map(|preview| media(preview, images, 1.0, p)),
        ),
        ComponentItem::Buttons(buttons) => row()
            .pt(4.0)
            .gap(8.0)
            .flex_wrap()
            .children(buttons.iter().map(|item| button(id, item, p))),
        ComponentItem::Select { placeholder, menu } => {
            let menu = menu.clone();
            let disabled = menu.get("disabled").and_then(serde_json::Value::as_bool) == Some(true);
            let face = row()
                .key(format!(
                    "menu-{id}-{}",
                    menu.get("custom_id")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                ))
                .h(36.0)
                .w(400.0)
                .px(12.0)
                .center_y()
                .justify_between()
                .radius(4.0)
                .fill(p.input)
                .child(
                    text(placeholder.as_str())
                        .font(BODY)
                        .color(p.muted)
                        .truncate(),
                )
                .child(icon(&icons::CHEVRON_DOWN, 18.0).color(p.muted));
            if disabled {
                face
            } else {
                face.hover(p.hover)
                    .cursor(Cursor::Pointer)
                    .role("button")
                    .label(placeholder.clone())
                    .focusable(true)
                    .on_press(move |s: &mut State| s.open_menu(id, &menu))
            }
        }
        ComponentItem::File { name, url } => {
            let url = url.clone();
            row()
                .max_w(400.0)
                .padding(12.0)
                .radius(6.0)
                .fill(p.input)
                .cursor(Cursor::Pointer)
                .role("link")
                .label(format!("Open {name}"))
                .on_press_tx(move |_s: &mut State, tx: &mut Tx| open_url(&url, tx))
                .child(text(name.as_str()).font(BODY).color(p.link).truncate())
        }
        ComponentItem::Divider => el().w_full().h(1.0).fill(p.separator),
        ComponentItem::Section {
            items,
            thumbnail,
            button: accessory,
        } => {
            let body = col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(6.0)
                .children(items.iter().map(|item| component(id, item, images, p)));
            let mut section = row().w_full().gap(12.0).child(body);
            if let Some(thumbnail) = thumbnail {
                let longest =
                    super::message::preview_size(thumbnail.width.max(thumbnail.height)).max(1.0);
                section = section.child(media(thumbnail, images, (80.0 / longest).min(1.0), p));
            }
            if let Some(accessory) = accessory {
                section = section.child(button(id, accessory, p));
            }
            section
        }
        ComponentItem::Container { color, items } => col()
            .max_w(560.0)
            .padding(12.0)
            .gap(8.0)
            .radius(6.0)
            .fill(p.card)
            .border_sides(
                [0.0, 0.0, 0.0, if color.is_some() { 4.0 } else { 0.0 }],
                color
                    .and_then(super::discord_color)
                    .unwrap_or(Color::TRANSPARENT),
            )
            .children(items.iter().map(|item| component(id, item, images, p))),
    }
}

fn button(id: MessageId, item: &ButtonItem, p: &Palette) -> El {
    let fill = match item.tone {
        ButtonTone::Primary => p.accent,
        ButtonTone::Secondary => p.selected,
        ButtonTone::Success => p.online,
        ButtonTone::Danger => p.danger,
    };
    let base = |fill: Color, color: Color| {
        row()
            .h(32.0)
            .px(16.0)
            .center()
            .radius(4.0)
            .fill(fill)
            .role("button")
            .label(item.label.clone())
            .child(text(item.label.as_str()).font(NAME).color(color))
    };
    match &item.target {
        ButtonTarget::None => base(fill.alpha(0.4), p.muted),
        ButtonTarget::Url(url) => {
            let url = url.clone();
            base(fill, Color::WHITE)
                .key(format!("link-button-{id}-{url}"))
                .hover(p.hover)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press_tx(move |_s: &mut State, tx: &mut Tx| open_url(&url, tx))
        }
        ButtonTarget::Custom(custom) => {
            let custom = custom.clone();
            base(fill, Color::WHITE)
                .key(format!("button-{id}-{custom}"))
                .hover(p.hover)
                .press(p.selected)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(move |s: &mut State| s.press_button(id, custom.clone()))
        }
    }
}
