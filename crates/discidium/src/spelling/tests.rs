use super::*;

const KNOWN: [&str; 14] = [
    "a", "and", "brown", "fox", "here", "is", "it", "jumped", "look", "over", "please", "quick",
    "the", "this",
];

fn misspelled(text: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut start = None;
    for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (start, c.is_alphabetic()) {
            (None, true) => start = Some(at),
            (Some(from), false) => {
                if !KNOWN.contains(&text[from..at].to_lowercase().as_str()) {
                    found.push((from, at));
                }
                start = None;
            }
            (None, false) | (Some(_), true) => {}
        }
    }
    found
}

fn marked(text: &str) -> Vec<&str> {
    marked_with(text, true)
}

fn marked_with(text: &str, english: bool) -> Vec<&str> {
    let wrong = misspelled(text);
    let language = if english { "en" } else { "ru" };
    let skipped = unchecked(text, &wrong, &[language.to_owned()]);
    wrong
        .into_iter()
        .filter(|(start, end)| {
            !skipped
                .iter()
                .any(|skip| skip.start < *end && *start < skip.end)
        })
        .map(|(start, end)| &text[start..end])
        .collect()
}

#[test]
fn marks_typos_in_english() {
    assert_eq!(marked("teh quick brown fox"), ["teh"]);
    assert_eq!(marked("teh qiuck"), ["teh", "qiuck"]);
    assert_eq!(
        marked("the **qiuck** fox, (jumpd) over"),
        ["qiuck", "jumpd"]
    );
    assert_eq!(marked("look: teh fox"), ["teh"]);
}

#[test]
fn leaves_code_alone() {
    assert_eq!(marked("look `teh fxo` teh"), ["teh"]);
    assert_eq!(marked("look ``teh ` fxo`` here"), [""; 0]);
    assert_eq!(marked("```rust\nfn mian() {}\n```\nteh fox"), ["teh"]);
    assert_eq!(marked("teh fox\n```\nlet fxo"), ["teh"]);
    assert_eq!(marked("look `fxo\nteh fox"), ["teh"]);
}

#[test]
fn leaves_names_links_and_commands_alone() {
    for text in [
        "/shurg",
        "@adda look here",
        "#genral is here",
        ":thumbsupp: it is",
        "look :thumbsupp",
        "https://exmaple.com/teh",
        "exmaple.com is here",
        "adda@exmaple.com",
        "teh_fox is here",
        "C:\\Usres is here",
    ] {
        assert_eq!(marked(text), [""; 0], "{text}");
    }
}

#[test]
fn leaves_other_languages_alone() {
    assert_eq!(marked("ich habe keine Ahnung"), [""; 0]);
    assert_eq!(marked("привет"), [""; 0]);
    assert_eq!(marked("teh fox привет мир"), ["teh"]);
    assert_eq!(
        marked("ich habe keine Ahnung\nteh quick brown fox"),
        ["teh"]
    );
    assert_eq!(marked("ich habe keine Ahnung\nwarum nicht"), [""; 0]);
}

#[test]
fn many_typos_in_english_stay_marked() {
    assert_eq!(
        marked("I\u{2019}m gona recieve teh pakage tmrw"),
        ["I", "m", "gona", "recieve", "teh", "pakage", "tmrw"]
    );
    assert_eq!(
        marked("teh qiuck brwn jumpd (and) it"),
        ["teh", "qiuck", "brwn", "jumpd"]
    );
    assert!(ONLY_ENGLISH.is_sorted());
}

#[test]
fn english_is_another_language_without_an_english_dictionary() {
    let text = "what should they eat (and) drink";
    assert_eq!(marked_with(text, false), [""; 0]);
    assert!(!marked_with(text, true).is_empty());

    assert!(is_english("en-US"));
    assert!(!is_english("enm"));
    assert_eq!(
        unchecked("привт", &[(0, 10)], &["en".into(), "ru".into()]),
        Vec::<Range<usize>>::new()
    );
}

#[test]
fn ranges_stay_right_after_wide_characters() {
    assert_eq!(marked("é\u{3000}look\u{a0}teh ünd_so fox"), ["é", "teh"]);
    assert_eq!(marked("🦊 teh\r\nfox 🦊 qiuck"), ["teh", "qiuck"]);
}

#[test]
fn a_single_typo_can_get_suggestions_in_any_script() {
    for word in ["привт", "καλημέα", "teh"] {
        assert_eq!(marked_with(word, false), [word]);
    }
}
