use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use discidium_outside::{Launch, Link, Outside, PluginProcess};
use discidium_plugin::{Ask, Host, Node, Piece, Plugin, Slot};
use serde_json::json;
use tempfile::TempDir;

const PATIENCE: Duration = Duration::from_secs(30);
const PROGRAM: &str = env!("CARGO_BIN_EXE_discidium");

const FINE: &str = "import discidium
import discidium/ui

pub fn main() {
  discidium.plugin()
  |> discidium.add_to_composer(fn(_) { [ui.text(\"here\")] })
}
";

const BUSY: &str = "import discidium.{Do, ShowNotice, After}

pub fn main() {
  discidium.remembering(start: fn(_) {
    #(1, [Do(ShowNotice(\"busy\")), After(10, Nil)])
  }, update: fn(state, _) { #(loop(state), []) })
}

fn loop(n: Int) -> Int {
  loop(n + 1)
}
";

type Held = Arc<Mutex<Vec<Child>>>;

fn launch(held: &Held) -> Launch {
    let held = Arc::clone(held);
    Arc::new(move || {
        let mut process = Command::new(PROGRAM)
            .arg("--plugin-process")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let link = Link {
            input: Box::new(process.stdin.take().unwrap()),
            output: Box::new(process.stdout.take().unwrap()),
            process: None,
        };
        held.lock().unwrap().push(process);
        Ok(link)
    })
}

fn plugin(name: &str, main: &str, process: &Arc<PluginProcess>) -> (Outside, TempDir) {
    let folder = tempfile::tempdir().unwrap();
    let manifest = json!({"api": 1, "name": name, "description": "Tests."});
    std::fs::create_dir(folder.path().join("src")).unwrap();
    std::fs::write(folder.path().join("plugin.json"), manifest.to_string()).unwrap();
    std::fs::write(folder.path().join("src/main.gleam"), main).unwrap();
    let plugin = Outside::open(folder.path(), Arc::clone(process), None).unwrap();
    (plugin, folder)
}

fn start(plugin: &Outside) -> Receiver<Ask> {
    let (sender, asks) = channel();
    let host = Host::new(move |ask| {
        let _ = sender.send(ask);
    });
    plugin.start(host, &plugin.about().values(&BTreeMap::new()));
    asks
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < PATIENCE, "{what} never happened");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for_text(plugin: &Outside, asks: &Receiver<Ask>, expected: &str) {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let ask = asks
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|error| panic!("waiting for {expected:?} in the composer: {error}"));
        assert_eq!(ask, Ask::Redraw);
        if let Some(Piece::Add(nodes)) = plugin.draw(&Slot::ComposerTools)
            && matches!(nodes.as_slice(), [Node::Text { text, .. }] if text == expected)
        {
            return;
        }
    }
}

#[test]
fn a_crash_stops_the_plugin_that_was_running_and_brings_the_rest_back() {
    let held = Held::default();
    let cache = tempfile::tempdir().unwrap();
    let process = PluginProcess::new(launch(&held), Some(cache.path().to_owned()));
    let (fine, folder) = plugin("Fine", FINE, &process);
    let (busy, _busy) = plugin("Busy", BUSY, &process);
    let fine_asks = start(&fine);
    wait_for_text(&fine, &fine_asks, "here");
    std::fs::write(
        folder.path().join("src/main.gleam"),
        FINE.replace("here", "back"),
    )
    .unwrap();
    let busy_asks = start(&busy);
    let next = |asks: &Receiver<Ask>| asks.recv_timeout(PATIENCE).unwrap();
    assert_eq!(next(&busy_asks), Ask::Notice("busy".to_owned()));
    std::thread::sleep(Duration::from_millis(300));

    let mut first = held.lock().unwrap().remove(0);
    first.kill().unwrap();
    first.wait().unwrap();
    assert_eq!(next(&busy_asks), Ask::Stopped("it crashed".to_owned()));
    busy.stop();
    wait_for_text(&fine, &fine_asks, "back");

    fine.stop();
    let mut second = held.lock().unwrap().remove(0);
    until("the process ending", || {
        second.try_wait().unwrap().is_some()
    });
}

#[test]
fn a_process_that_dies_for_no_reason_is_not_started_forever() {
    let held = Held::default();
    let process = PluginProcess::new(launch(&held), None);
    let (fine, _folder) = plugin("Fine", FINE, &process);
    let asks = start(&fine);
    let mut launched = 0;
    loop {
        let ask = asks.recv_timeout(PATIENCE).unwrap();
        if let Ask::Stopped(why) = ask {
            assert!(why.contains("keeps crashing"), "{why}");
            break;
        }
        assert_eq!(ask, Ask::Redraw);
        std::thread::sleep(Duration::from_millis(300));
        assert!(asks.try_iter().all(|ask| ask == Ask::Redraw));
        let next = held.lock().unwrap().pop();
        if let Some(mut next) = next {
            launched += 1;
            next.kill().unwrap();
            next.wait().unwrap();
        }
    }
    assert_eq!(launched, 3);
}

fn alone(config: &Path, asked: &str) -> Child {
    Command::new(PROGRAM)
        .arg(asked)
        .env("HOME", config)
        .env("XDG_CONFIG_HOME", config)
        .env("XDG_DATA_HOME", config)
        .env("APPDATA", config)
        .env("LOCALAPPDATA", config)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

#[test]
fn the_plugin_process_touches_nothing_and_ends_with_the_app() {
    let config = tempfile::tempdir().unwrap();
    let mut process = alone(config.path(), "--plugin-process");
    let input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    let mut hello = String::new();
    output.read_line(&mut hello).unwrap();
    assert!(hello.starts_with(r#"{"hello":"#), "{hello}");
    assert!(process.try_wait().unwrap().is_none());
    drop(input);
    let start = Instant::now();
    assert!(process.wait().unwrap().success());
    assert!(start.elapsed() < Duration::from_secs(5));
    let mut rest = String::new();
    output.read_to_string(&mut rest).unwrap();
    process
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut rest)
        .unwrap();
    assert_eq!(rest, "");
    assert_eq!(std::fs::read_dir(config.path()).unwrap().count(), 0);
}

#[test]
fn the_compiler_answers_and_ends() {
    let config = tempfile::tempdir().unwrap();
    let mut process = alone(config.path(), "--plugin-compiler");
    let sources = json!([{"name": "main.gleam", "code": FINE}]);
    let mut input = process.stdin.take().unwrap();
    input.write_all(sources.to_string().as_bytes()).unwrap();
    drop(input);
    let answer = process.wait_with_output().unwrap();
    let answer: serde_json::Value = serde_json::from_slice(&answer.stdout).unwrap();
    assert!(answer["Ok"]["plugin/main.mjs"].is_string(), "{answer}");
    assert_eq!(std::fs::read_dir(config.path()).unwrap().count(), 0);
}

#[test]
fn another_version_says_which_plugins_it_cannot_run() {
    let folder = tempfile::tempdir().unwrap();
    let write = |name: &str, manifest: serde_json::Value, main: &str| {
        let folder = folder.path().join(name);
        std::fs::create_dir_all(folder.join("src")).unwrap();
        std::fs::write(folder.join("plugin.json"), manifest.to_string()).unwrap();
        std::fs::write(folder.join("src/main.gleam"), main).unwrap();
        folder
    };
    let gone = "import discidium\n\npub fn main() {\n  discidium.no_longer_here()\n}\n";
    let named = |name: &str| json!({"api": 1, "name": name, "description": "Tests."});
    let folders = [
        write("fine", named("Fine"), FINE),
        write("outdated", named("Outdated"), gone),
        write("unreadable", json!({"api": 1}), FINE),
    ];
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let asked = discidium_outside::warnings(Command::new(PROGRAM), &folders);
    let warnings = runtime.block_on(asked).unwrap();
    let named = warnings
        .iter()
        .map(|warning| (warning.plugin.as_str(), warning.trouble.as_str()));
    assert_eq!(
        named.collect::<Vec<_>>(),
        [("Outdated", "Incompatible"), ("unreadable", "Incompatible")]
    );
}
