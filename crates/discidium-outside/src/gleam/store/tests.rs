use super::*;

fn source(code: &str) -> Vec<Source> {
    vec![Source {
        name: "main.gleam".to_owned(),
        code: code.to_owned(),
    }]
}

#[test]
fn compiled_plugins_are_reused_until_something_changes() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("compiled");
    let store = |code: &str| Store::new(&cache, Path::new("quote"), &source(code));
    let modules = Modules::from([("a.mjs".to_owned(), "export {}".to_owned())]);
    assert_eq!(store("one").load(), None);
    store("one").save(&modules);
    assert_eq!(store("one").load(), Some(modules.clone()));
    assert_eq!(store("two").load(), None);
    store("two").save(&modules);
    assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);

    let path = store("two").path;
    let saved = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, saved.replace("export {}", "export { }")).unwrap();
    assert_eq!(store("two").load(), None);
}
