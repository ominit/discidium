use super::*;

fn compiled(files: &[(&str, &str)]) -> Result<Modules, String> {
    let sources: Vec<Source> = files
        .iter()
        .map(|(name, code)| Source {
            name: (*name).to_owned(),
            code: (*code).to_owned(),
        })
        .collect();
    compile(&sources)
}

fn problem(files: &[(&str, &str)]) -> String {
    compiled(files).unwrap_err()
}

const SHORTEST: &str = "import discidium\n\npub fn main() {\n  discidium.plugin()\n}\n";

#[test]
fn only_what_a_plugin_uses_is_kept() {
    let modules = compiled(&[("main.gleam", SHORTEST)]).unwrap();
    assert!(modules.contains_key(ENTRY));
    assert!(!modules.contains_key("gleam_stdlib/dict.mjs"));
    let size: usize = modules.values().map(String::len).sum();
    assert!(size < 40_000, "{size}");
}

#[test]
fn modules_beside_main_can_be_imported() {
    let main = "import discidium\nimport talk/words\n\npub fn main() {\n  words.said()\n  discidium.plugin()\n}\n";
    let words = "pub fn said() {\n  \"hi\"\n}\n";
    let modules = compiled(&[("main.gleam", main), ("talk/words.gleam", words)]).unwrap();
    assert!(modules.contains_key("plugin/talk/words.mjs"));
}

#[test]
fn mistakes_are_explained_the_way_gleam_does() {
    let main = "import discidium\n\npub fn main() {\n  discidium.plugin() + 1\n}\n";
    let why = problem(&[("main.gleam", main)]);
    assert!(why.starts_with("error: Type mismatch"), "{why}");
    assert!(why.contains("src/main.gleam:4:3"), "{why}");
    let why = problem(&[("main.gleam", "pub fn main( {")]);
    assert!(why.contains("Syntax error"), "{why}");
    assert!(why.contains("src/main.gleam:1"), "{why}");
}

#[test]
fn a_plugin_must_return_a_plugin_from_main() {
    for main in [
        "pub fn main() {\n  1\n}\n",
        "fn main() {\n  1\n}\npub fn other() {\n  main()\n}\n",
        "import discidium\n\npub fn main(_: Int) {\n  discidium.plugin()\n}\n",
    ] {
        let why = problem(&[("main.gleam", main)]);
        assert!(why.contains("pub fn main()"), "{why}");
    }
}

#[test]
fn plugins_can_not_reach_javascript() {
    for (code, line) in [
        (
            "@external(javascript, \"./x.mjs\", \"x\")\npub fn x() -> Nil\n",
            1,
        ),
        (
            "\n@external(erlang, \"x\", \"x\")\npub fn x() -> Nil {\n  Nil\n}\n",
            2,
        ),
        (
            "@external(javascript, \"./x.d.ts\", \"X\")\npub type X\n",
            1,
        ),
    ] {
        let why = problem(&[("main.gleam", SHORTEST), ("x.gleam", code)]);
        assert!(why.contains("only be written in Gleam"), "{why}");
        assert!(why.contains(&format!("src/x.gleam:{line}")), "{why}");
    }
    let harmless = format!("{SHORTEST}\npub const words = \"@external(javascript)\"\n");
    assert!(compiled(&[("main.gleam", &harmless)]).is_ok());
}

#[test]
fn plugins_can_not_replace_the_library() {
    for name in ["discidium.gleam", "discidium/ui.gleam", "gleam/list.gleam"] {
        let why = problem(&[("main.gleam", SHORTEST), (name, "pub const a = 1\n")]);
        assert!(why.contains("belongs to Discidium's library"), "{why}");
    }
}

#[test]
fn paths_read_the_same_on_every_system() {
    let problem = "at /src\\talk\\words.gleam:1 and /src/main.gleam:2".to_owned();
    let modules = ["main", "talk/words"].map(str::to_owned);
    assert_eq!(
        with_plain_paths(problem, &modules),
        "at src/talk/words.gleam:1 and src/main.gleam:2"
    );
}
