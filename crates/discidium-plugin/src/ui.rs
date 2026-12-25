use discidium_core::model::UserId;
use serde::Deserialize;

use crate::Message;

#[derive(Clone, Copy, Debug)]
pub enum Slot<'a> {
    MessageText(&'a Message),
    MessageBelow(&'a Message),
    MessageTools(&'a Message),
    ComposerTools,
    Reaction(&'a Reaction<'a>),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Face {
    pub id: UserId,
    pub name: String,
    pub initials: String,
    pub avatar: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct Reaction<'a> {
    pub count: u32,
    pub people: &'a [Face],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Add(Vec<Node>),
    Replace(Vec<Node>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tone {
    #[default]
    Normal,
    Quiet,
    Strong,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Node {
    Text {
        text: String,
        #[serde(default)]
        tone: Tone,
    },
    Markdown {
        text: String,
    },
    Button {
        label: String,
        #[serde(default)]
        icon: Option<String>,
        press: String,
    },
    Row {
        children: Vec<Node>,
    },
    Column {
        children: Vec<Node>,
    },
    #[serde(skip_deserializing)]
    People {
        people: Vec<Face>,
        more: u32,
    },
}
