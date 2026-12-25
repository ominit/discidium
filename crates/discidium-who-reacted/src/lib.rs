use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard, PoisonError};

use discidium_core::Middleware;
use discidium_core::model::{ChannelId, MessageId};
use discidium_plugin::{
    About, Ask, Choice, Host, Kind, Node, Piece, Plugin, Reach, Setting, Slot, Values,
};

const SHOW: &str = "show";

struct Running {
    host: Host,
    show: usize,
}

pub struct WhoReacted {
    about: About,
    running: Mutex<Option<Running>>,
}

impl Default for WhoReacted {
    fn default() -> Self {
        let choice = |count: u8| Choice {
            value: count.to_string(),
            label: count.to_string(),
        };
        Self {
            about: About {
                name: "Who reacted".to_owned(),
                description: "Shows the avatars of people who reacted. Asks Discord for each reaction on screen, which its own app doesn't do.".to_owned(),
                author: None,
                version: None,
                reach: vec![Reach::Reactions],
                settings: vec![Setting {
                    key: SHOW.to_owned(),
                    label: "Most avatars on one reaction".to_owned(),
                    kind: Kind::Choice {
                        default: "5".to_owned(),
                        options: [1, 3, 5].map(choice).into(),
                    },
                }],
            },
            running: Mutex::new(None),
        }
    }
}

impl WhoReacted {
    fn running(&self) -> MutexGuard<'_, Option<Running>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn shown(values: &Values) -> usize {
    values.text(SHOW).parse().unwrap_or(1)
}

impl Plugin for WhoReacted {
    fn about(&self) -> &About {
        &self.about
    }

    fn start(&self, host: Host, values: &Values) {
        *self.running() = Some(Running {
            host,
            show: shown(values),
        });
    }

    fn stop(&self) {
        *self.running() = None;
    }

    fn configure(&self, values: &Values) {
        if let Some(running) = self.running().as_mut() {
            running.show = shown(values);
        }
    }

    fn on_screen(&self, channel: ChannelId, reacted: &BTreeSet<MessageId>) {
        if let Some(running) = self.running().as_ref()
            && !reacted.is_empty()
        {
            running.host.ask(Ask::LoadReactors {
                channel,
                messages: reacted.iter().copied().collect(),
            });
        }
    }

    fn draw(&self, slot: &Slot<'_>) -> Option<Piece> {
        let Slot::Reaction(reaction) = slot else {
            return None;
        };
        if reaction.people.is_empty() {
            return None;
        }
        let show = self.running().as_ref()?.show;
        let people: Vec<_> = reaction.people.iter().take(show).cloned().collect();
        let known = u32::try_from(people.len()).unwrap_or(u32::MAX);
        Some(Piece::Add(vec![Node::People {
            more: reaction.count.saturating_sub(known),
            people,
        }]))
    }
}

impl Middleware for WhoReacted {
    fn name(&self) -> &str {
        &self.about.name
    }
}

#[cfg(test)]
mod tests;
