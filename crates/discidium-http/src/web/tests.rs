use super::*;

#[test]
fn reads_the_build_number_from_the_page() {
    let page = r#"<script>window.GLOBAL_ENV = {"API_VERSION":9,"BUILD_NUMBER":"698700","RELEASE_CHANNEL":"stable"}</script>"#;
    assert_eq!(parse(page), Some(698_700));
}

#[test]
fn rejects_a_page_without_a_usable_number() {
    assert_eq!(parse("<html></html>"), None);
    assert_eq!(parse(r#"{"BUILD_NUMBER":""}"#), None);
    assert_eq!(parse(r#"{"BUILD_NUMBER":"abc"}"#), None);
}
