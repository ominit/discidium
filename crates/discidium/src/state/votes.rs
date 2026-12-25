use std::collections::BTreeSet;

use super::*;
use crate::snapshot::PollItem;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Ballot {
    pub picked: BTreeSet<u32>,
    pub results: bool,
}

impl ClientScreen {
    fn poll_in(&self, message: MessageId) -> Option<&PollItem> {
        self.message(message)?
            .poll
            .as_ref()
            .filter(|poll| poll.open)
    }

    fn cast(&mut self, message: MessageId, answers: Vec<u32>) {
        if let Some(channel) = self.channel {
            self.session.vote(channel, message, answers);
        }
    }
}

impl State {
    pub fn pick_answer(&mut self, message: MessageId, answer: u32) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(several) = client.poll_in(message).map(|poll| poll.several) else {
            return;
        };
        let picked = &mut client.ballots.entry(message).or_default().picked;
        if several {
            if !picked.remove(&answer) {
                picked.insert(answer);
            }
        } else {
            *picked = BTreeSet::from([answer]);
        }
    }

    pub fn show_results(&mut self, message: MessageId, on: bool) {
        if let Some(client) = self.client_mut() {
            client.ballots.entry(message).or_default().results = on;
        }
    }

    pub fn cast_vote(&mut self, message: MessageId) {
        if let Some(client) = self.client_mut()
            && client.poll_in(message).is_some()
            && let Some(ballot) = client.ballots.remove(&message)
            && !ballot.picked.is_empty()
        {
            client.cast(message, ballot.picked.into_iter().collect());
        }
    }

    pub fn remove_vote(&mut self, message: MessageId) {
        if let Some(client) = self.client_mut()
            && client.poll_in(message).is_some()
        {
            client.ballots.remove(&message);
            client.cast(message, Vec::new());
        }
    }
}
