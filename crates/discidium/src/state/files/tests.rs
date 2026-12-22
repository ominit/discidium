use super::*;

#[test]
fn random_names_keep_only_the_ending() {
    for (original, ending) in [
        ("holiday photo.PNG", ".PNG"),
        ("backup.tar.gz", ".tar.gz"),
        ("Makefile", ""),
        ("ünï.txt", ".txt"),
    ] {
        let name = random_name(original);
        assert!(name.ends_with(ending), "{name}");
        assert_eq!(name.len(), RANDOM_NAME + ending.len());
        assert_ne!(name, random_name(original));
    }
    assert!(random_name("SPOILER_cat.png").starts_with(SPOILER));
}
