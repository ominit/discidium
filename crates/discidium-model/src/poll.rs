use serde::{Deserialize, Serialize};

use crate::{ChannelId, MessageId, ReactionEmoji, UserId};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Poll {
    pub question: PollMedia,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub answers: Vec<PollAnswer>,
    #[serde(default)]
    pub expiry: Option<String>,
    #[serde(default)]
    pub allow_multiselect: bool,
    #[serde(default)]
    pub results: Option<PollResults>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PollMedia {
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub emoji: Option<ReactionEmoji>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PollAnswer {
    pub answer_id: u32,
    pub poll_media: PollMedia,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PollResults {
    #[serde(default)]
    pub is_finalized: bool,
    #[serde(default)]
    pub answer_counts: Vec<PollCount>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PollCount {
    pub id: u32,
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub me_voted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PollVote {
    pub user_id: UserId,
    pub channel_id: ChannelId,
    pub message_id: MessageId,
    pub answer_id: u32,
}

impl Poll {
    pub fn votes(&self, answer: u32) -> (u32, bool) {
        self.results
            .as_ref()
            .and_then(|results| {
                results
                    .answer_counts
                    .iter()
                    .find(|count| count.id == answer)
            })
            .map_or((0, false), |count| (count.count, count.me_voted))
    }

    pub fn my_votes(&self) -> Vec<u32> {
        self.results
            .iter()
            .flat_map(|results| &results.answer_counts)
            .filter(|count| count.me_voted)
            .map(|count| count.id)
            .collect()
    }

    pub fn set_my_votes(&mut self, answers: &[u32]) {
        for answer in self.my_votes() {
            if !answers.contains(&answer) {
                self.vote(answer, false, true);
            }
        }
        for answer in answers {
            self.vote(*answer, true, true);
        }
    }

    pub fn is_finalized(&self) -> bool {
        self.results
            .as_ref()
            .is_some_and(|results| results.is_finalized)
    }

    pub fn vote(&mut self, answer: u32, added: bool, mine: bool) {
        let counts = &mut self
            .results
            .get_or_insert_with(PollResults::default)
            .answer_counts;
        let index = counts.iter().position(|count| count.id == answer);
        let count = match index.and_then(|index| counts.get_mut(index)) {
            Some(count) => count,
            None => {
                counts.push(PollCount {
                    id: answer,
                    count: 0,
                    me_voted: false,
                });
                let Some(count) = counts.last_mut() else {
                    return;
                };
                count
            }
        };
        if mine && count.me_voted == added {
            return;
        }
        count.count = if added {
            count.count.saturating_add(1)
        } else {
            count.count.saturating_sub(1)
        };
        if mine {
            count.me_voted = added;
        }
    }
}

#[cfg(test)]
mod tests;
