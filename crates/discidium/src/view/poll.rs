use rune::{Color, Cursor, El, ScrollSpec, Tx, col, el, icon, row, text, text_input};

use super::controls::{Tone, button, dialog, icon_button, section, strong, switch};
use super::emoji::emoji_face;
use crate::icons;
use crate::images::Images;
use crate::palette::{BODY, Palette, SMALL, SMALL_STRONG, TITLE};
use crate::state::polls::{Answer, DURATIONS, FEWEST_ANSWERS, MOST_ANSWERS, PollDraft};
use crate::state::{Spot, State};

fn answer_line(
    answer: &Answer,
    number: usize,
    removable: bool,
    images: &Images,
    p: &Palette,
) -> El {
    let id = answer.id;
    let face = match &answer.emoji {
        Some(choice) => emoji_face(choice, 22.0, images, p),
        None => icon(&icons::EMOJI, 20.0).color(p.muted),
    };
    let field = text_input(&answer.text, BODY)
        .single_line()
        .key(format!("poll-answer-{id}"))
        .label(format!("Answer {number}"))
        .placeholder(format!("Answer {number}"), p.faint)
        .color(p.text)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .on_edit(move |s: &mut State| s.poll_answer(id))
        .on_submit(|s: &mut State, _tx| s.add_poll_answer());
    row()
        .key(format!("poll-line-{id}"))
        .w_full()
        .h(42.0)
        .pl(4.0)
        .pr(4.0)
        .gap(6.0)
        .center_y()
        .radius(8.0)
        .fill(p.chat)
        .border(1.0, p.outline)
        .child(
            el().key(format!("poll-emoji-{id}"))
                .size(34.0, 34.0)
                .radius(6.0)
                .center()
                .hover(p.hover)
                .cursor(Cursor::Pointer)
                .role("button")
                .label(format!("Emoji for answer {number}"))
                .help("Choose an emoji")
                .focusable(true)
                .on_press(move |s: &mut State, tx: &mut Tx| s.choose_poll_emoji(id, Spot::of(tx)))
                .child(face),
        )
        .child(field)
        .children(removable.then(|| {
            icon_button(
                format!("poll-remove-{id}"),
                "Remove this answer",
                &icons::TRASH,
                32.0,
                p,
            )
            .on_press(move |s: &mut State| s.remove_poll_answer(id))
        }))
}

fn durations(hours: u32, p: &Palette) -> El {
    row()
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .children(DURATIONS.map(|(choice, label)| {
            let on = choice == hours;
            row()
                .key(format!("poll-hours-{choice}"))
                .h(30.0)
                .px(12.0)
                .center_y()
                .radius(15.0)
                .fill(if on { p.accent } else { p.selected })
                .hover(p.hover)
                .cursor(Cursor::Pointer)
                .role("radio")
                .checked(on)
                .label(label)
                .focusable(true)
                .on_press(move |s: &mut State| s.set_poll_hours(choice))
                .child(
                    text(label)
                        .font(SMALL_STRONG)
                        .color(if on { Color::WHITE } else { p.text }),
                )
        }))
}

pub(super) fn view(poll: &PollDraft, images: &Images, p: &Palette) -> El {
    let removable = poll.answers.len() > FEWEST_ANSWERS;
    let question = text_input(&poll.question, BODY)
        .single_line()
        .key("poll-question")
        .label("Question")
        .placeholder("What do you want to ask?", p.faint)
        .color(p.text)
        .w_full()
        .padding(10.0)
        .radius(8.0)
        .fill(p.chat)
        .border(1.0, p.outline)
        .on_edit(|s: &mut State| s.poll_question());
    let body = col()
        .key("poll-body")
        .w_full()
        .shrink()
        .min_h(0.0)
        .gap(8.0)
        .scroll(ScrollSpec::default())
        .child(section("Question", p))
        .child(question)
        .child(section("Answers", p).pt(6.0))
        .children(
            poll.answers
                .iter()
                .zip(1..)
                .map(|(answer, number)| answer_line(answer, number, removable, images, p)),
        )
        .children((poll.answers.len() < MOST_ANSWERS).then(|| {
            row().child(
                button("poll-add", "Add an answer", Tone::Secondary, p)
                    .on_press(|s: &mut State| s.add_poll_answer()),
            )
        }))
        .child(section("Open for", p).pt(6.0))
        .child(durations(poll.hours, p))
        .child(
            row()
                .w_full()
                .py(6.0)
                .center_y()
                .justify_between()
                .child(strong("Allow several answers", p))
                .child(switch(
                    "poll-several",
                    "Allow several answers",
                    poll.several,
                    p,
                    |s: &mut State| s.toggle_poll_several(),
                )),
        );
    let send = if poll.sending { "Sending" } else { "Post poll" };
    let card = col()
        .w(480.0)
        .max_h(660.0)
        .padding(20.0)
        .gap(12.0)
        .child(text("Create a poll").font(TITLE).color(p.heading))
        .child(body)
        .children(poll.error.as_ref().map(|error| {
            text(error.as_str())
                .key("poll-error")
                .font(SMALL)
                .color(p.danger_text)
                .wrap()
        }))
        .child(
            row()
                .key("poll-footer")
                .w_full()
                .gap(8.0)
                .justify_end()
                .child(
                    button("poll-cancel", "Cancel", Tone::Secondary, p)
                        .on_press(|s: &mut State| s.close_poll()),
                )
                .child(
                    button("poll-send", send, Tone::Primary, p)
                        .preserve_focus_on_press(true)
                        .opacity(if poll.sending { 0.5 } else { 1.0 })
                        .on_press(|s: &mut State| s.send_poll()),
                ),
        );
    dialog(
        "poll-dialog",
        "Create a poll",
        p,
        |s: &mut State| s.close_poll(),
        card,
    )
}
