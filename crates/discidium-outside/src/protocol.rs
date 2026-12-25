use std::collections::BTreeMap;
use std::io::{self, BufRead, Read, Write};
use std::path::PathBuf;

use discidium_core::model::ChannelId;
use discidium_plugin::{Message, Values};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::drawings::{SlotName, Wanted};

pub const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "-", env!("SOURCE_KEY"));
const LONGEST_LINE: u64 = 64 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Order<'a> {
    Begin {
        ledger: PathBuf,
        cache: Option<PathBuf>,
    },
    Start {
        plugin: u32,
        folder: PathBuf,
        #[serde(borrow)]
        job: &'a RawValue,
    },
    Give {
        plugin: u32,
        #[serde(borrow)]
        job: &'a RawValue,
    },
    Stop {
        plugin: u32,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Job<'a> {
    Start(&'a Values),
    Configure(&'a Values),
    Message(&'a Message),
    Press(&'a str),
    Send(u32, &'a Draft),
    Draw { forget: bool, wanted: &'a [Wanted] },
    Fetched(u32, &'a Fetched),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Report {
    Hello { version: String },
    Did { plugin: u32, outcome: Outcome },
    Stopped { plugin: u32, why: String },
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Outcome {
    pub uses: Option<Uses>,
    pub changed: bool,
    pub problem: Option<String>,
    pub actions: Vec<Action>,
    pub answers: Vec<(u32, Answered)>,
    pub fetches: Vec<Fetch>,
    pub drawn: Option<Vec<String>>,
    pub logs: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Uses {
    pub messages: bool,
    pub sending: bool,
    pub slots: BTreeMap<SlotName, bool>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Insert(String),
    Copy(String),
    Notice(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Draft {
    pub text: String,
    pub channel: ChannelId,
    pub edit: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Answered {
    Text(String),
    Stop(String),
    Failed(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fetch {
    pub id: u32,
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Fetched {
    Response {
        status: u16,
        headers: Vec<(String, String)>,
        body: String,
    },
    Failure(String),
}

pub fn raw(value: &impl Serialize) -> io::Result<Box<RawValue>> {
    Ok(serde_json::value::to_raw_value(value)?)
}

pub fn write(output: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *output, value)?;
    output.write_all(b"\n")
}

pub fn read_line(input: &mut impl BufRead, line: &mut String) -> io::Result<bool> {
    line.clear();
    let read = input.take(LONGEST_LINE).read_line(line)?;
    if read > 0 && !line.ends_with('\n') {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(read > 0)
}
