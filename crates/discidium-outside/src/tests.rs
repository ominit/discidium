use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use discidium_core::http::{CreateMessage, Endpoint, NewPost};
use discidium_core::model::{ChannelId, MessageId, UserId};
use discidium_core::{Decision, Middleware};
use discidium_plugin::{Ask, Author, Host, Message, Node, Piece, Plugin, Slot, Tone};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;

mod limits;
mod online;

const PATIENCE: Duration = Duration::from_secs(20);

struct Desk {
    plugin: Outside,
    asks: Receiver<Ask>,
    early: RefCell<VecDeque<Ask>>,
    _folder: TempDir,
}

fn write_plugin(folder: &Path, reach: &[&str], sites: &[&str], main: &str) {
    let manifest = json!({
        "api": 1,
        "name": "Te\u{0}st",
        "description": "Tests.",
        "reach": reach,
        "sites": sites,
        "settings": [{"key": "loud", "label": "Loud", "type": "toggle", "default": false}],
    });
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(folder.join("plugin.json"), manifest.to_string()).unwrap();
    std::fs::write(folder.join("src/main.gleam"), main).unwrap();
}

fn start(plugin: &Outside) -> Receiver<Ask> {
    let (sender, asks) = channel();
    let host = Host::new(move |ask| {
        let _ = sender.send(ask);
    });
    plugin.start(host, &plugin.about().values(&BTreeMap::new()));
    asks
}

fn next(asks: &Receiver<Ask>) -> Ask {
    loop {
        let ask = asks.recv_timeout(PATIENCE).unwrap();
        if ask != Ask::Redraw {
            return ask;
        }
    }
}

impl Desk {
    fn new(main: &str) -> Self {
        Self::with(&["messages", "outgoing", "composer"], &[], None, main)
    }

    fn with(reach: &[&str], sites: &[&str], internet: Option<Internet>, main: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        write_plugin(folder.path(), reach, sites, main);
        let process = PluginProcess::new(on_a_thread(), None);
        let plugin = Outside::open(folder.path(), process, internet).unwrap();
        let asks = start(&plugin);
        Self {
            plugin,
            asks,
            early: RefCell::default(),
            _folder: folder,
        }
    }

    fn next(&self) -> Ask {
        let early = self.early.borrow_mut().pop_front();
        early.unwrap_or_else(|| next(&self.asks))
    }

    fn why_stopped(&self) -> String {
        let ask = self.next();
        let Ask::Stopped(why) = ask else {
            panic!("kept running: {ask:?}");
        };
        why
    }

    fn configure(&self, loud: bool) {
        let saved = BTreeMap::from([("loud".to_owned(), json!(loud))]);
        self.plugin.configure(&self.plugin.about().values(&saved));
    }

    fn drawn(&self, slot: &Slot<'_>, done: impl Fn(Option<&Piece>) -> bool) -> Option<Piece> {
        let start = Instant::now();
        while start.elapsed() < PATIENCE {
            let piece = self.plugin.draw(slot);
            if done(piece.as_ref()) {
                return piece;
            }
            if let Ok(ask) = self.asks.recv_timeout(Duration::from_millis(5))
                && ask != Ask::Redraw
            {
                assert!(!matches!(ask, Ask::Stopped(_)), "{ask:?}");
                self.early.borrow_mut().push_back(ask);
            }
        }
        panic!("never drawn: {:?}", self.early);
    }

    fn drawn_problem(&self) -> String {
        loop {
            self.plugin.draw(&Slot::ComposerTools);
            let ask = self.asks.recv_timeout(PATIENCE).unwrap();
            if let Ask::Failed(why) = ask {
                return why;
            }
            assert_eq!(ask, Ask::Redraw);
        }
    }

    fn send(&self, text: &str) -> impl Future<Output = (Decision, String)> + Send {
        send(&self.plugin, outgoing(text))
    }

    fn post(&self, text: &str) -> impl Future<Output = (Decision, String)> + Send {
        let post = Endpoint::CreatePost {
            channel: ChannelId::new(1),
            post: Box::new(NewPost {
                title: "Title".to_owned(),
                tags: Vec::new(),
                message: created(text),
            }),
            files: Vec::new(),
        };
        send(&self.plugin, post)
    }
}

async fn send(plugin: &Outside, mut endpoint: Endpoint) -> (Decision, String) {
    let decision = match plugin.request(&mut endpoint) {
        Some(answer) => answer.await,
        None => Decision::Continue,
    };
    let text = if let Endpoint::CreateMessage { message, .. } = endpoint {
        message.content
    } else if let Endpoint::CreatePost { post, .. } = endpoint {
        post.message.content
    } else {
        panic!("changed kind: {endpoint:?}");
    };
    (decision, text)
}

fn outgoing(text: &str) -> Endpoint {
    Endpoint::CreateMessage {
        channel: ChannelId::new(1),
        message: created(text),
    }
}

fn created(text: &str) -> CreateMessage {
    CreateMessage {
        mobile_network_type: None,
        content: text.to_owned(),
        nonce: None,
        tts: false,
        flags: 0,
        message_reference: None,
        allowed_mentions: None,
        attachments: Vec::new(),
        sticker_ids: Vec::new(),
        poll: None,
    }
}

fn message(text: &str) -> Message {
    Message {
        id: MessageId::new(9_007_199_254_740_993),
        channel: ChannelId::new(1),
        text: text.to_owned(),
        author: Author {
            id: UserId::new(2),
            name: "Ada".to_owned(),
            bot: false,
        },
        own: false,
    }
}

fn stopped_because(why: &str) -> Decision {
    Decision::Drop {
        why: Some(why.to_owned()),
    }
}

fn words(piece: Option<&Piece>) -> Vec<&str> {
    let nodes = match piece {
        Some(Piece::Add(nodes) | Piece::Replace(nodes)) => nodes.as_slice(),
        None => &[],
    };
    nodes
        .iter()
        .map(|node| match node {
            Node::Text { text, .. } | Node::Markdown { text } => text.as_str(),
            Node::Button { press, .. } => press.as_str(),
            Node::Row { .. } | Node::Column { .. } | Node::People { .. } => "",
        })
        .collect()
}

const SAY_IT: &str = r#"
import discidium.{InsertText, MessageTools}
import discidium/id
import discidium/settings
import discidium/ui
import gleam/string

pub fn main() {
  discidium.plugin()
  |> discidium.add_to_message(MessageTools, fn(options, message) {
    let words = id.to_string(message.id) <> message.text
    case settings.is_on(options, "loud") {
      True -> [ui.button("Say it", InsertText(string.uppercase(words)))]
      False -> [ui.button("Say it", InsertText(words))]
    }
  })
}
"#;

#[test]
fn buttons_and_settings_reach_the_plugin() {
    let desk = Desk::new(SAY_IT);
    let hello = message("hello");
    let slot = Slot::MessageTools(&hello);
    let press = |desk: &Desk| {
        let piece = desk.drawn(&slot, |piece| piece.is_some());
        desk.plugin.press(words(piece.as_ref())[0]);
        desk.next()
    };
    let said = |text: &str| Ask::Insert(format!("9007199254740993{text}"));
    assert_eq!(press(&desk), said("hello"));
    desk.configure(true);
    let start = Instant::now();
    while press(&desk) != said("HELLO") {
        assert!(start.elapsed() < PATIENCE);
    }
}

const COUNTER: &str = r#"
import discidium.{After, Do, MessageBelow, MessageText, ShowNotice}
import discidium/settings
import discidium/ui
import gleam/dict
import gleam/int
import gleam/option

pub type State {
  State(loud: Bool, seen: dict.Dict(String, Int))
}

pub type Msg {
  Heard(String)
  Changed(Bool)
  Later
}

pub fn main() {
  discidium.remembering(start: fn(options) {
    #(State(settings.is_on(options, "loud"), dict.new()), [After(20, Later)])
  }, update:)
  |> discidium.on_settings(fn(options) { Changed(settings.is_on(options, "loud")) })
  |> discidium.on_message(fn(_, message) { [Heard(message.author.name)] })
  |> discidium.add_to_message(MessageBelow, fn(state, message) {
    case dict.get(state.seen, message.author.name) {
      Ok(count) -> [ui.quiet(int.to_string(count)), ui.row([ui.strong("in a row")])]
      Error(_) -> []
    }
  })
  |> discidium.replace_in_message(MessageText, fn(state, message) {
    case state.loud {
      True -> [ui.markdown(message.text <> "!")]
      False -> [ui.markdown(message.text)]
    }
  })
}

fn update(state: State, msg: Msg) {
  case msg {
    Heard(name) -> {
      let seen = dict.upsert(state.seen, name, fn(count) { option.unwrap(count, 0) + 1 })
      #(State(..state, seen:), [])
    }
    Changed(loud) -> #(State(..state, loud:), [])
    Later -> #(state, [Do(ShowNotice("later"))])
  }
}
"#;

#[test]
fn a_plugin_remembers_between_messages_and_settings() {
    let desk = Desk::new(COUNTER);
    assert_eq!(desk.next(), Ask::Notice("later".to_owned()));
    let hi = message("hi");
    let below = Slot::MessageBelow(&hi);
    let count = |wanted: &'static str| {
        desk.plugin.heard(&hi);
        let piece = desk.drawn(&below, |piece| words(piece).first() == Some(&wanted));
        let quiet = Node::Text {
            text: wanted.to_owned(),
            tone: Tone::Quiet,
        };
        assert!(matches!(piece, Some(Piece::Add(nodes)) if nodes[0] == quiet));
    };
    count("1");
    count("2");
    let text = Slot::MessageText(&hi);
    let piece = desk.drawn(&text, |piece| words(piece) == ["hi"]);
    assert!(matches!(piece, Some(Piece::Replace(_))));
    desk.configure(true);
    desk.drawn(&text, |piece| words(piece) == ["hi!"]);
    count("3");
}

const SENDER: &str = r#"
import discidium.{Send, Stop}

pub fn main() {
  discidium.plugin()
  |> discidium.on_send(fn(_, draft) {
    case draft.text {
      "hi" -> Send("hello")
      "secret" -> Stop("that is a secret")
      "broken" -> panic as "no idea"
      "loop" -> Send(loop(draft.text))
      text -> Send(text)
    }
  })
}

fn loop(text: String) -> String {
  case text {
    "" -> text
    _ -> loop(text)
  }
}
"#;

#[tokio::test]
async fn messages_are_changed_stopped_or_left_alone() {
    let desk = Desk::new(SENDER);
    let sent = |text: &str| (Decision::Continue, text.to_owned());
    assert_eq!(desk.send("hi").await, sent("hello"));
    assert_eq!(desk.send("other").await, sent("other"));
    assert_eq!(desk.post("hi").await, sent("hello"));
    assert_eq!(
        desk.send("secret").await.0,
        stopped_because("that is a secret")
    );
    let Decision::Drop { why: Some(why) } = desk.send("broken").await.0 else {
        panic!("sent anyway");
    };
    assert_eq!(why, "no idea (src/main.gleam:10)");
    assert_eq!(desk.next(), Ask::Failed(why));
    assert_eq!(desk.send("hi").await, sent("hello"));
    assert_eq!(
        desk.send("loop").await.0,
        stopped_because("it stopped before it was done")
    );
    let why = desk.why_stopped();
    assert!(why.contains("without a break"), "{why}");
}

#[tokio::test]
async fn a_plugin_reaches_only_what_its_manifest_lists() {
    for (line, reach) in [
        (
            "discidium.on_send(fn(_, _) { discidium.Send(\"changed\") })",
            "outgoing",
        ),
        ("discidium.on_message(fn(_, _) { [] })", "messages"),
        (
            "discidium.add_to_message(discidium.MessageText, fn(_, _) { [] })",
            "messages",
        ),
    ] {
        let main =
            format!("import discidium\n\npub fn main() {{\n  discidium.plugin() |> {line}\n}}\n");
        let desk = Desk::with(&[], &[], None, &main);
        let why = desk.why_stopped();
        assert!(why.contains(&format!("\"{reach}\"")), "{why}");
        assert_eq!(desk.send("hi").await, (Decision::Continue, "hi".to_owned()));
    }
    let main = r#"
import discidium.{InsertText}
import discidium/ui

pub fn main() {
  discidium.plugin()
  |> discidium.add_to_composer(fn(_) { [ui.button("Write", InsertText("x"))] })
}
"#;
    let desk = Desk::with(&[], &[], None, main);
    let piece = desk.drawn(&Slot::ComposerTools, |piece| piece.is_some());
    desk.plugin.press(words(piece.as_ref())[0]);
    let Ask::Failed(why) = desk.next() else {
        panic!("inserted");
    };
    assert!(why.contains("\"composer\""), "{why}");
}

#[test]
fn a_mistake_in_the_code_is_shown_as_gleam_writes_it() {
    let desk = Desk::new("import discidium\n\npub fn main() {\n  discidium.plugn()\n}\n");
    let why = desk.why_stopped();
    assert!(why.contains("src/main.gleam:4"), "{why}");
    assert!(why.contains("Did you mean `plugin`?"), "{why}");
}

const LIBRARY: &str = include_str!("tests/library.gleam");

#[test]
fn the_library_works_inside_a_plugin() {
    let desk = Desk::new(LIBRARY);
    let every: Vec<Value> = Vec::new();
    assert_eq!(
        desk.next(),
        Ask::Notice(json!({"wrong": every}).to_string())
    );
}

#[test]
fn the_process_runs_only_while_a_plugin_is_on() {
    let folder = tempfile::tempdir().unwrap();
    write_plugin(folder.path(), &["messages", "composer"], &[], SAY_IT);
    let process = PluginProcess::new(on_a_thread(), None);
    let open = || Outside::open(folder.path(), Arc::clone(&process), None).unwrap();
    let (first, second) = (open(), open());
    assert!(!process.is_running());
    let _asks = [start(&first), start(&second)];
    assert!(process.is_running());
    first.stop();
    assert!(process.is_running());
    second.stop();
    assert!(!process.is_running());
    let _asks = start(&first);
    process.close();
    assert!(!process.is_running());
}

static SAMPLES: LazyLock<std::path::PathBuf> =
    LazyLock::new(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("samples"));

#[test]
fn every_sample_compiles() {
    let mut found = 0;
    for sample in std::fs::read_dir(&*SAMPLES).unwrap() {
        let process = PluginProcess::new(on_a_thread(), None);
        let folder = sample.unwrap().path();
        let plugin = Outside::open(&folder, process, None).unwrap();
        let asks = start(&plugin);
        let first = asks.recv_timeout(PATIENCE).unwrap();
        assert_eq!(first, Ask::Redraw, "{}", folder.display());
        found += 1;
    }
    assert_eq!(found, 3);
}

fn sample(name: &str) -> (Outside, Receiver<Ask>) {
    let process = PluginProcess::new(on_a_thread(), None);
    let plugin = Outside::open(&SAMPLES.join(name), process, None).unwrap();
    let asks = start(&plugin);
    (plugin, asks)
}

fn eventually(plugin: &Outside, slot: &Slot<'_>, done: impl Fn(&[&str]) -> bool) -> String {
    let start = Instant::now();
    while start.elapsed() < PATIENCE {
        let piece = plugin.draw(slot);
        let words = words(piece.as_ref());
        if done(&words) {
            return words.first().copied().unwrap_or_default().to_owned();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("never drawn");
}

#[test]
fn the_quote_sample_quotes_every_line() {
    let (plugin, asks) = sample("quote");
    let said = message("one\ntwo");
    let button = eventually(&plugin, &Slot::MessageTools(&said), |words| {
        !words.is_empty()
    });
    plugin.press(&button);
    let quoted = "> one\n> two\n> -# Ada\n".to_owned();
    assert_eq!(next(&asks), Ask::Insert(quoted));
}

#[test]
fn the_tally_sample_counts_from_the_chosen_number() {
    let (plugin, _asks) = sample("tally");
    let said = message("hi");
    let below = Slot::MessageBelow(&said);
    let running = Instant::now();
    while plugin.draw(&below).is_none() {
        assert!(running.elapsed() < PATIENCE);
        plugin.heard(&said);
        std::thread::sleep(Duration::from_millis(20));
    }
    let counted = eventually(&plugin, &below, |words| !words.is_empty());
    assert!(counted.ends_with("messages since you opened Discidium"));
    assert!(!counted.starts_with("1 "), "{counted}");
}
