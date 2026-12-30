use serde_json::json;

use super::*;

fn versions(news: &News, newest: &str) -> Vec<String> {
    let releases = news.up_to(newest).into_iter();
    releases.map(|release| release.version).collect()
}

fn published(current: &str) -> News {
    let entry = |version: &str| json!({"version": version, "notes": "- Fix calls\n"});
    let news = News::default();
    let history = ["0.1.0-10", "0.1.0-9", "0.1.0-8", "0.1.0-7"].map(entry);
    let manifest = json!({"release": {"history": history}});
    news.publish(&manifest.to_string(), current);
    news
}

#[test]
fn every_version_that_was_skipped_is_listed() {
    let news = published("0.1.0-8");
    assert_eq!(versions(&news, "0.1.0-10"), ["0.1.0-10", "0.1.0-9"]);
    assert_eq!(versions(&news, "0.1.0-9"), ["0.1.0-9"]);
    assert_eq!(versions(&published("0.1.0-9"), "0.1.0-10"), ["0.1.0-10"]);
    assert_eq!(versions(&published("0.1.0-2"), "0.1.0-10").len(), 4);
}

#[test]
fn history_is_sorted_before_stopping_at_the_installed_version() {
    let news = News::default();
    let history = [11, 9, 8, 10, 7].map(|build| {
        json!({
            "version": format!("0.1.0-{build}"),
            "published": format!("2026-01-01T00:00:{build:02}Z")
        })
    });
    let manifest = json!({"release": {"history": history}}).to_string();
    news.publish(&manifest, "0.1.0-10");
    assert_eq!(versions(&news, "0.1.0-11"), ["0.1.0-11"]);
    news.publish(&manifest, "0.1.0-8");
    assert_eq!(
        versions(&news, "0.1.0-11"),
        ["0.1.0-11", "0.1.0-10", "0.1.0-9"]
    );
}

#[test]
fn a_release_has_its_changes_and_its_date() {
    let news = News::default();
    let history = json!([{
        "version": "0.1.0-7",
        "published": "1970-01-01T00:00:05Z",
        "notes": "- Fix calls on Macs\n\n* Add an icon\n",
    }]);
    let manifest = json!({"release": {"history": history}});
    news.publish(&manifest.to_string(), "0.1.0-6");
    let wanted = Release {
        version: "0.1.0-7".to_owned(),
        published_ms: Some(5000),
        changes: vec!["Fix calls on Macs".to_owned(), "Add an icon".to_owned()],
    };
    assert_eq!(news.up_to("0.1.0-7"), [wanted]);
}

#[test]
fn a_version_without_news_is_still_named() {
    let news = News::default();
    news.publish("not json", "0.1.0-6");
    assert_eq!(versions(&news, "0.1.0-7"), ["0.1.0-7"]);
}
