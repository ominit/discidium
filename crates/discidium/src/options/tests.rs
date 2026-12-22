use super::*;

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|arg| (*arg).to_owned()).collect()
}

#[test]
fn parses_paths() {
    let options = Options::parse(&args(&["--record", "out.jsonl"])).unwrap();
    assert_eq!(options.record, Some(PathBuf::from("out.jsonl")));
    assert_eq!(Options::parse(&[]).unwrap(), Options::default());
}

#[test]
fn rejects_bad_input() {
    assert!(Options::parse(&args(&["--replay"])).is_err());
    assert!(Options::parse(&args(&["--nope"])).is_err());
    assert!(Options::parse(&args(&["--replay", "a", "--record", "b"])).is_err());
}
