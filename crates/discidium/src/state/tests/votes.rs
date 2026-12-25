use super::*;

const VOTES: &str = "/channels/4102/polls/3301/answers/@me";

fn votes(rt: &Runtime<State>) -> Option<Vec<(u32, bool)>> {
    let client = rt.state.client()?;
    let messages = &client.snapshot.channel.as_ref()?.messages;
    let poll = messages.iter().find_map(|message| message.poll.as_ref())?;
    let answers = poll.answers.iter();
    Some(answers.map(|answer| (answer.count, answer.mine)).collect())
}

fn with_poll() -> Harness {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.change(|state| {
        let client = state.client_mut().unwrap();
        client.place = Place::Guild(GuildId::new(4000));
        client.open(ChannelId::new(4102));
    });
    h.frames_until(|rt| rt.find("result-3301-2").is_some());
    h
}

#[test]
fn a_vote_is_removed_picked_again_and_cast() {
    let mut h = with_poll();
    assert_eq!(votes(&h.rt).unwrap(), [(5, true), (2, false), (1, false)]);
    h.click("unvote-3301");
    h.frames_until(|rt| rt.find("answer-3301-2").is_some());
    assert_eq!(votes(&h.rt).unwrap()[0], (4, false));
    h.click("vote-3301");
    assert_eq!(posted(&h.rt, "PUT", VOTES).len(), 1, "nothing is picked");
    h.click("answer-3301-2");
    assert!(h.rt.find("answer-3301-2").is_some());
    h.click("vote-3301");
    h.frames_until(|rt| votes(rt).is_some_and(|votes| votes[1].1));
    h.frames_until(|rt| posted(rt, "PUT", VOTES).len() == 2);
    let sent = posted(&h.rt, "PUT", VOTES);
    assert_eq!(sent[0], json!({"answer_ids": []}));
    assert_eq!(sent[1], json!({"answer_ids": [2]}));
    assert_eq!(votes(&h.rt).unwrap(), [(4, false), (3, true), (1, false)]);
}

#[test]
fn results_can_be_seen_before_voting() {
    let mut h = with_poll();
    h.click("unvote-3301");
    h.frames_until(|rt| rt.find("results-3301").is_some());
    h.click("results-3301");
    assert!(h.rt.find("result-3301-1").is_some());
    assert!(h.rt.find("vote-3301").is_none());
    h.click("back-3301");
    assert!(h.rt.find("answer-3301-1").is_some());
}
