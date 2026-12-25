use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use discidium_core::model::MessageId;
use discidium_plugin::{Message, Node};
use serde::{Deserialize, Serialize};

const REMEMBERED: usize = 2000;
const MOST_NODES: usize = 200;
const DEEPEST: usize = 8;
const LONGEST: usize = 8000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SlotName {
    MessageText,
    MessageBelow,
    MessageTools,
    ComposerTools,
}

impl SlotName {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MessageText => "message-text",
            Self::MessageBelow => "message-below",
            Self::MessageTools => "message-tools",
            Self::ComposerTools => "composer-tools",
        }
    }

    pub const fn shows_messages(self) -> bool {
        !matches!(self, Self::ComposerTools)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub slot: SlotName,
    pub message: Option<MessageId>,
}

impl Key {
    pub fn name(self) -> String {
        match self.message {
            Some(message) => format!("{}:{message}", self.slot.as_str()),
            None => self.slot.as_str().to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Wanted {
    key: String,
    slot: SlotName,
    message: Option<Message>,
    #[serde(skip)]
    place: Key,
    #[serde(skip)]
    stamp: u64,
}

struct Drawing {
    stamp: u64,
    nodes: Vec<Node>,
}

#[derive(Default)]
pub struct Drawings {
    done: BTreeMap<Key, Drawing>,
    wanted: Vec<Wanted>,
    generation: u64,
    forget: bool,
}

pub struct Look {
    pub nodes: Vec<Node>,
    pub asked: bool,
}

impl Drawings {
    pub fn look(&mut self, slot: SlotName, message: Option<&Message>) -> Look {
        let mut hasher = DefaultHasher::new();
        (self.generation, message).hash(&mut hasher);
        let stamp = hasher.finish();
        let key = Key {
            slot,
            message: message.map(|message| message.id),
        };
        let nodes = match self.done.get(&key) {
            Some(known) if known.stamp == stamp => {
                return Look {
                    nodes: known.nodes.clone(),
                    asked: false,
                };
            }
            Some(known) => known.nodes.clone(),
            None => Vec::new(),
        };
        if self.done.len() >= REMEMBERED {
            self.done.clear();
            self.wanted.clear();
            self.forget = true;
        }
        let first = self.wanted.is_empty();
        self.wanted.push(Wanted {
            key: key.name(),
            slot,
            place: key,
            message: message.cloned(),
            stamp,
        });
        self.done.insert(
            key,
            Drawing {
                stamp,
                nodes: nodes.clone(),
            },
        );
        Look {
            nodes,
            asked: first,
        }
    }

    pub fn take_wanted(&mut self) -> (bool, Vec<Wanted>) {
        (
            std::mem::take(&mut self.forget),
            std::mem::take(&mut self.wanted),
        )
    }

    pub fn finish(&mut self, wanted: &Wanted, nodes: Vec<Node>) -> bool {
        match self.done.get_mut(&wanted.place) {
            Some(known) if known.stamp == wanted.stamp => {
                std::mem::replace(&mut known.nodes, nodes) != known.nodes
            }
            Some(_) | None => false,
        }
    }

    pub const fn outdate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }
}

pub fn read(drawn: &str) -> Result<Vec<Node>, String> {
    let nodes: Vec<Node> = serde_json::from_str(drawn).map_err(|error| error.to_string())?;
    let mut size = Size::default();
    size.measure(&nodes, 1);
    if size.nodes > MOST_NODES || size.depth > DEEPEST || size.text > LONGEST {
        return Err(format!(
            "that is too much to draw in one place. The most is {MOST_NODES} pieces, {DEEPEST} levels and {LONGEST} bytes of text"
        ));
    }
    Ok(nodes)
}

#[derive(Default)]
struct Size {
    nodes: usize,
    depth: usize,
    text: usize,
}

impl Size {
    fn measure(&mut self, nodes: &[Node], depth: usize) {
        self.depth = self.depth.max(depth);
        self.nodes += nodes.len();
        for node in nodes {
            match node {
                Node::Text { text, .. } | Node::Markdown { text } => self.text += text.len(),
                Node::Button { label, .. } => self.text += label.len(),
                Node::Row { children } | Node::Column { children } => {
                    self.measure(children, depth + 1);
                }
                Node::People { .. } => {}
            }
        }
    }
}

#[cfg(test)]
mod tests;
