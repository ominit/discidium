use super::*;

fn edit() -> ProfileEdit {
    let saved = Saved {
        name: "Ada".to_owned(),
        accent: Some(0x00ab_cdef),
        ..Saved::default()
    };
    ProfileEdit::new(None, saved)
}

#[test]
fn only_what_changed_is_saved() {
    let mut edit = edit();
    assert!(!edit.is_changed());
    edit.about.insert(" Hello ");
    let changes = edit.changes().unwrap();
    assert_eq!(changes.about.as_deref(), Some("Hello"));
    assert_eq!((changes.name, changes.accent), (None, None));

    edit.name = TextEdit::new("");
    edit.accent = TextEdit::new("");
    edit.avatar = Some(None);
    let changes = edit.changes().unwrap();
    assert_eq!(changes.name, Some(None), "an empty name shows the username");
    assert_eq!(changes.accent, Some(None));
    assert_eq!(changes.avatar, Some(None));
}

#[test]
fn colors_are_read_with_or_without_the_hash() {
    assert_eq!(read_color("#5865F2"), Ok(Some(0x0058_65f2)));
    assert_eq!(read_color("5865f2"), Ok(Some(0x0058_65f2)));
    assert_eq!(read_color(" "), Ok(None));
    assert_eq!(read_color("blue"), Err(()));
    assert_eq!(read_color("#12345"), Err(()));
}

#[test]
fn text_that_is_too_long_is_explained() {
    let mut edit = edit();
    edit.about.insert(&"a".repeat(LONGEST_ABOUT + 1));
    assert!(edit.is_changed());
    assert!(edit.changes().unwrap_err().contains("190"));
}
