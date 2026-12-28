use super::*;

const NEVER_ENDS: &str = r#"
import discidium

pub fn main() {
  loop()
}

fn loop() -> discidium.Plugin(Int, Nil) {
  loop()
}
"#;

#[test]
fn a_plugin_that_never_ends_is_stopped() {
    let start = Instant::now();
    let why = Desk::new(NEVER_ENDS).why_stopped();
    assert!(why.contains("without a break"), "{why}");
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_plugin_that_fills_its_memory_is_stopped() {
    let why = Desk::new(
        r#"
import discidium

pub fn main() {
  let bits = 65 * 1024 * 1024 * 8
  let _ = <<0:size(bits)>>
  discidium.plugin()
}
"#,
    )
    .why_stopped();
    assert_eq!(why, "it used more than 64 MB of memory");
}

#[test]
fn endless_recursion_is_a_mistake_not_a_crash() {
    let desk = Desk::new(
        r#"
import discidium.{CopyText}
import discidium/ui

pub fn main() {
  discidium.plugin()
  |> discidium.add_to_composer(fn(_) { [ui.quiet(deeper("a")), ui.button("b", CopyText("b"))] })
}

fn deeper(text: String) -> String {
  "a" <> deeper(text)
}
"#,
    );
    let start = Instant::now();
    assert_eq!(
        desk.drawn_problem(),
        "A function called itself too many times"
    );
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn one_plugin_hanging_leaves_the_others_running() {
    let hangs = tempfile::tempdir().unwrap();
    write_plugin(hangs.path(), &[], &[], NEVER_ENDS);
    let works = tempfile::tempdir().unwrap();
    write_plugin(works.path(), &["messages", "composer"], &[], SAY_IT);
    let process = PluginProcess::new(on_a_thread(), None);
    let open = |folder: &TempDir| Outside::open(folder.path(), Arc::clone(&process), None).unwrap();
    let (hanging, working) = (open(&hangs), open(&works));
    let (hung, asks) = (start(&hanging), start(&working));
    let hello = message("hello");
    let waiting = Instant::now();
    while working.draw(&Slot::MessageTools(&hello)).is_none() {
        assert!(waiting.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(matches!(next(&hung), Ask::Stopped(_)));
    hanging.stop();
    assert!(asks.try_iter().all(|ask| ask == Ask::Redraw));
    assert!(working.draw(&Slot::MessageTools(&hello)).is_some());
}
