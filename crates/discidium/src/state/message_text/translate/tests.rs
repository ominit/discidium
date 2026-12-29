use serde_json::json;

use super::*;

#[test]
fn only_the_translated_message_is_in_the_request_body() {
    let words = "2 + 2 = 4 & bonjour!\n東京";
    let encoded = payload(words);
    let fields = form_urlencoded::parse(encoded.as_bytes()).collect::<Vec<_>>();
    assert_eq!(fields, [("q".into(), words.into())]);
}

#[test]
fn rejects_empty_or_partial_translations() {
    assert!(parse(&json!([[], null, "en"])).is_none());
    assert!(parse(&json!([[["   "]]])).is_none());
    assert!(parse(&json!([[["hello"], [null]]])).is_none());
}

#[test]
fn locale_preserves_the_writing_system() {
    assert_eq!(language("zh-TW").0, "zh-TW");
    assert_eq!(language("zh-CN").0, "zh-CN");
    assert_eq!(language("fr-CA").0, "fr");
    assert_eq!(language("unknown").0, "en");
}
