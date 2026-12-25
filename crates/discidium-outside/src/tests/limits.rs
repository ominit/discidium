use super::*;

fn stopped(code: &str) -> String {
    Desk::new(&format!(
        "import discidium\nimport gleam/list\n\npub fn main() {{\n  let _ = list.length(work([1]))\n  discidium.plugin()\n}}\n\n{code}"
    ))
    .why_stopped()
}

#[test]
fn a_plugin_that_never_ends_is_stopped() {
    let start = Instant::now();
    let why = stopped("fn work(all: List(Int)) -> List(Int) {\n  work(all)\n}\n");
    assert!(why.contains("without a break"), "{why}");
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_plugin_that_fills_its_memory_is_stopped() {
    let why = stopped("fn work(all: List(Int)) -> List(Int) {\n  work([1, ..all])\n}\n");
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
    write_plugin(
        hangs.path(),
        &[],
        &[],
        "import discidium\n\npub fn main() {\n  loop(1)\n}\n\nfn loop(n: Int) -> discidium.Plugin(Int, Nil) {\n  loop(n + 1)\n}\n",
    );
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
