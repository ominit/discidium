use super::*;
use crate::state::polls::PollDraft;

const MESSAGES: &str = "/channels/2101/messages";

fn draft(h: &Harness) -> Option<&PollDraft> {
    h.state().client().unwrap().poll.as_ref()
}

fn opened() -> Harness {
    let mut h = in_general();
    h.click("attach");
    h.click("attach-poll");
    assert!(draft(&h).is_some());
    h
}

fn write(h: &mut Harness, question: &str, answers: [&str; 2]) {
    h.change(|state| state.poll_question().insert(question));
    for (id, answer) in (0..).zip(answers) {
        h.change(|state| state.poll_answer(id).insert(answer));
    }
}

#[test]
fn a_poll_is_written_posted_and_ended() {
    let mut h = opened();
    write(&mut h, "Lunch?", ["Soup", "Bread"]);
    h.click("poll-add");
    h.click("poll-emoji-0");
    assert!(h.rt.find("picker-gifs").is_none());
    h.change(|state| state.emoji_field().insert("fire"));
    h.rt.frame(0.0);
    h.change(|state| state.pick_emoji(None));
    assert!(h.state().client().unwrap().emoji.is_none());
    h.click("poll-hours-4");
    h.click("poll-several");
    h.click("poll-send");
    h.frames_until(|rt| !posted(rt, "POST", MESSAGES).is_empty());
    let poll = posted(&h.rt, "POST", MESSAGES).remove(0)["poll"].clone();
    assert_eq!(poll["answers"].as_array().unwrap().len(), 2);
    assert_eq!(
        poll["answers"][0]["poll_media"],
        json!({"text": "Soup", "emoji": {"name": "🔥"}})
    );
    assert_eq!(
        (&poll["duration"], &poll["allow_multiselect"]),
        (&json!(4), &json!(true))
    );
    h.frames_until(|rt| rt.state.client().unwrap().poll.is_none());

    let newest = |rt: &Runtime<State>| {
        let channel = rt.state.client().unwrap().snapshot.channel.as_ref();
        let last = channel.unwrap().messages.last().unwrap();
        (last.id, last.poll.as_ref().map(|poll| poll.open))
    };
    h.frames_until(|rt| newest(rt).1 == Some(true));
    let (message, _) = newest(&h.rt);
    h.change(|state| state.open_message_menu(message, Spot::default()));
    h.click(&format!("end-poll-{message}"));
    let path = format!("/channels/2101/polls/{message}/expire");
    assert!(posted(&h.rt, "POST", &path).is_empty());
    h.click("confirm-yes");
    h.frames_until(|rt| newest(rt).1 == Some(false));
    h.change(|state| state.open_message_menu(message, Spot::default()));
    h.rt.frame(0.0);
    assert!(h.rt.find(&format!("end-poll-{message}")).is_none());
}

#[test]
fn an_unfinished_or_refused_poll_stays_open() {
    let mut h = opened();
    write(&mut h, "Lunch?", ["Soup", " "]);
    h.click("poll-send");
    assert!(h.rt.find("poll-error").is_some());
    assert!(posted(&h.rt, "POST", MESSAGES).is_empty());
    h.change(|state| state.poll_answer(1).insert("Bread"));
    let refusal = json!({"message": "Polls are off here", "code": 0});
    let fake = h.state().backend.replay.as_ref().unwrap();
    fake.respond("POST", MESSAGES, 403, refusal);
    h.click("poll-send");
    h.frames_until(|rt| {
        let poll = rt.state.client().unwrap().poll.as_ref().unwrap();
        poll.error
            .as_deref()
            .is_some_and(|error| error.contains("Polls are off here"))
    });
    assert!(!draft(&h).unwrap().sending);
}

#[test]
fn escape_closes_the_emoji_picker_before_the_poll() {
    let mut h = opened();
    h.click("poll-emoji-1");
    h.change(State::escape);
    assert!(h.state().client().unwrap().emoji.is_none());
    assert!(draft(&h).is_some());
    h.change(State::escape);
    assert!(draft(&h).is_none());
    h.click("attach");
    h.change(State::escape);
    h.rt.frame(0.0);
    assert!(h.rt.find("attach-menu").is_none());
}

#[test]
fn an_unfinished_poll_waits_in_its_channel_through_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("unsent/1000/unsent.json");
    let general = |h: &mut Harness| {
        h.frames_until(|rt| connected(rt) && rt.state.client().unwrap().keeping.seen.is_some());
        h.click("guild-2000");
        h.change(|state| state.select_channel(ChannelId::new(2101)));
        h.frames_until(|rt| rt.find("msg-3005").is_some());
    };
    let mut h = Harness::build_in(Recording::demo(), None, Some(dir.path().to_owned()));
    general(&mut h);
    h.change(State::open_poll);
    h.change(State::close_poll);
    assert!(h.state().client().unwrap().polls.is_empty());
    h.change(State::open_poll);
    write(&mut h, "Lunch?", ["Soup", ""]);
    h.change(State::add_poll_answer);
    h.change(|state| state.set_poll_hours(4));
    h.change(|state| state.select_channel(ChannelId::new(2102)));
    assert!(draft(&h).is_none());

    let mut h = h.restart();
    general(&mut h);
    h.change(State::open_poll);
    let poll = draft(&h).unwrap();
    assert_eq!(poll.question.text, "Lunch?");
    let answers = poll.answers.iter();
    let answers: Vec<_> = answers
        .map(|one| (one.id, one.text.text.as_str()))
        .collect();
    assert_eq!(answers, [(0, "Soup"), (1, ""), (2, "")]);
    assert_eq!(poll.hours, 4);
    h.change(|state| state.poll_answer(1).insert("Bread"));
    h.change(State::send_poll);
    h.frames_until(|rt| rt.state.client().unwrap().poll.is_none());
    h.frames_until(|_| !file.exists());
    h.change(State::open_poll);
    assert_eq!(draft(&h).unwrap().question.text, "");
}
