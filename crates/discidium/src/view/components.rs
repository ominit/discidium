use discidium_core::model::MessageId;
use rune::{Color, Cursor, El, SurfaceFit, Tx, col, el, icon, row, text};

use super::controls::{Tone, button as push_button, open_url};
use super::message::{embed_text, media, opens};
use crate::icons;
use crate::images::Images;
use crate::palette::{BODY, DETAIL, DETAIL_STRONG, NAME, Palette, SMALL_STRONG};
use crate::snapshot::{
    ButtonItem, ButtonTarget, ButtonTone, ComponentItem, PollAnswerItem, PollItem, votes,
};
use crate::state::State;
use crate::state::votes::Ballot;

const POLL_WIDTH: f32 = 470.0;
const POLL_PADDING: f32 = 16.0;
const FACE: f32 = 24.0;
const MARK: f32 = 20.0;

pub(super) struct Voting<'a> {
    pub ballot: Option<&'a Ballot>,
    pub allowed: bool,
}

fn answer_face(answer: &PollAnswerItem, images: &Images, p: &Palette) -> Option<El> {
    if let Some(url) = &answer.image {
        let blank = el().size(FACE, FACE);
        return Some(match images.get(url) {
            Some(image) => blank.pixels_fit(image.pixels(), SurfaceFit::Fit),
            None => blank.radius(4.0).fill(p.selected),
        });
    }
    let emoji = answer.emoji.as_deref()?;
    Some(text(emoji).font(NAME).color(p.text))
}

fn mark(on: bool, several: bool, fill: Color, p: &Palette) -> El {
    let shape = el()
        .size(MARK, MARK)
        .radius(if several { 5.0 } else { MARK / 2.0 })
        .center();
    if on {
        shape
            .fill(fill)
            .child(icon(&icons::CHECK, 14.0).color(Color::WHITE))
    } else {
        shape.border(2.0, p.text)
    }
}

fn answer_row(answer: &PollAnswerItem, bar: Option<El>, images: &Images, p: &Palette) -> El {
    row()
        .w_full()
        .min_h(50.0)
        .px(16.0)
        .py(8.0)
        .gap(10.0)
        .center_y()
        .clip_rounded(8.0)
        .fill(p.input)
        .border(1.0, Color::TRANSPARENT)
        .children(bar)
        .children(answer_face(answer, images, p))
        .child(
            text(answer.label.as_str())
                .font(DETAIL_STRONG)
                .color(p.text)
                .wrap_anywhere()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
}

fn choice(
    id: MessageId,
    poll: &PollItem,
    answer: &PollAnswerItem,
    picked: bool,
    images: &Images,
    p: &Palette,
) -> El {
    let number = answer.id;
    let line = answer_row(answer, None, images, p)
        .key(format!("answer-{id}-{number}"))
        .hover_border(p.faint)
        .cursor(Cursor::Pointer)
        .role(if poll.several { "checkbox" } else { "radio" })
        .label(answer.label.clone())
        .checked(picked)
        .focusable(true)
        .on_press(move |s: &mut State| s.pick_answer(id, number))
        .child(mark(picked, poll.several, p.accent, p));
    if picked {
        line.fill(p.chip_mine)
            .border(1.0, p.accent)
            .hover_border(p.accent)
    } else {
        line
    }
}

fn result(
    id: MessageId,
    poll: &PollItem,
    answer: &PollAnswerItem,
    images: &Images,
    p: &Palette,
) -> El {
    let won = poll.is_winner(answer);
    let ink = if won { p.online } else { p.accent };
    let lit = answer.mine || won;
    let share = f32::from(answer.percent) / 100.0;
    let bar = el()
        .w((POLL_WIDTH - 2.0 * POLL_PADDING) * share)
        .pin(Some(0.0), Some(0.0), None, Some(0.0))
        .fill(if lit { ink.alpha(0.25) } else { p.selected });
    let line = answer_row(answer, Some(bar), images, p)
        .key(format!("result-{id}-{}", answer.id))
        .label(format!(
            "{}: {}, {}%",
            answer.label,
            votes(answer.count),
            answer.percent
        ))
        .child(text(votes(answer.count)).font(SMALL_STRONG).color(p.text))
        .child(
            text(format!("{}%", answer.percent))
                .font(NAME)
                .color(p.text),
        )
        .children(answer.mine.then(|| mark(true, poll.several, ink, p)));
    if lit { line.border(1.0, ink) } else { line }
}

pub(super) fn poll_card(
    id: MessageId,
    poll: &PollItem,
    voting: &Voting<'_>,
    images: &Images,
    p: &Palette,
) -> El {
    let voted = poll.voted();
    let peeking = voting.ballot.is_some_and(|ballot| ballot.results);
    let can_vote = poll.open && voting.allowed;
    let choosing = can_vote && !voted && !peeking;
    let picked = |answer: u32| voting.ballot.is_some_and(|b| b.picked.contains(&answer));
    let mut buttons = row().gap(16.0).center_y();
    if choosing {
        let ready = voting.ballot.is_some_and(|b| !b.picked.is_empty());
        let vote = push_button(format!("vote-{id}"), "Vote", Tone::Primary, p);
        buttons = buttons
            .child(
                row()
                    .key(format!("results-{id}"))
                    .cursor(Cursor::Pointer)
                    .role("button")
                    .label("Show results")
                    .focusable(true)
                    .hover_group()
                    .child(
                        text("Show results")
                            .font(SMALL_STRONG)
                            .color(p.text)
                            .group_color(p.heading),
                    )
                    .on_press(move |s: &mut State| s.show_results(id, true)),
            )
            .child(if ready {
                vote.on_press(move |s: &mut State| s.cast_vote(id))
            } else {
                vote.disabled(true).cursor(Cursor::NotAllowed).opacity(0.5)
            });
    } else if can_vote && voted {
        buttons = buttons.child(
            push_button(format!("unvote-{id}"), "Remove vote", Tone::Secondary, p)
                .on_press(move |s: &mut State| s.remove_vote(id)),
        );
    } else if can_vote {
        buttons = buttons.child(
            push_button(format!("back-{id}"), "Go back to vote", Tone::Secondary, p)
                .on_press(move |s: &mut State| s.show_results(id, false)),
        );
    }
    let heading = col()
        .w_full()
        .gap(4.0)
        .child(
            text(poll.question.as_str())
                .font(NAME)
                .color(p.heading)
                .wrap_anywhere(),
        )
        .children(poll.open.then(|| {
            text(if poll.several {
                "Select one or more answers"
            } else {
                "Select one answer"
            })
            .font(DETAIL)
            .color(p.muted)
        }));
    let footer = row()
        .w_full()
        .min_h(34.0)
        .justify_between()
        .center_y()
        .child(
            row()
                .key(format!("poll-votes-{id}"))
                .gap(8.0)
                .center_y()
                .child(text(poll.votes.as_str()).font(DETAIL_STRONG).color(p.text))
                .child(el().size(4.0, 4.0).radius(2.0).fill(p.muted))
                .child(text(poll.time.as_str()).font(DETAIL).color(p.muted)),
        )
        .child(buttons);
    col()
        .key(format!("poll-{id}"))
        .w(POLL_WIDTH)
        .max_w_full()
        .padding(POLL_PADDING)
        .gap(12.0)
        .radius(8.0)
        .fill(p.sidebar)
        .border(1.0, p.separator)
        .child(heading)
        .child(
            col()
                .w_full()
                .gap(8.0)
                .children(poll.answers.iter().map(|answer| {
                    if choosing {
                        choice(id, poll, answer, picked(answer.id), images, p)
                    } else {
                        result(id, poll, answer, images, p)
                    }
                })),
        )
        .child(footer)
}

pub(super) fn component(id: MessageId, item: &ComponentItem, images: &Images, p: &Palette) -> El {
    match item {
        ComponentItem::Text(rendered) => embed_text(rendered, BODY, images, p),
        ComponentItem::Media(previews) => {
            row()
                .gap(4.0)
                .flex_wrap()
                .children(
                    previews
                        .iter()
                        .enumerate()
                        .map(|(index, (preview, picture))| {
                            let face = media(preview, images, 1.0, p);
                            opens(face, format!("media-{id}-{index}"), picture.as_ref())
                        }),
                )
        }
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
                .on_press(move |_s: &mut State, tx: &mut Tx| open_url(&url, tx))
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
                .on_press(move |_s: &mut State, tx: &mut Tx| open_url(&url, tx))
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
