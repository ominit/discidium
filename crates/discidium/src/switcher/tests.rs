use discidium_replay::Recording;

use super::*;
use crate::demo;

fn labels(query: &str) -> Vec<(String, String)> {
    search(&demo::cache(&Recording::demo()), query)
        .into_iter()
        .map(|hit| (hit.label, hit.place))
        .collect()
}

#[test]
fn prefers_names_that_start_with_the_query() {
    let found = labels("gen");
    assert_eq!(
        found.first().unwrap(),
        &("general".to_owned(), "Rust Corner".to_owned())
    );
    let found = labels("a");
    assert_eq!(found.first().map(|(label, _)| label.as_str()), Some("Ada"));
    assert!(found.iter().any(|(label, _)| label == "announcements"));
    assert!(
        found.iter().any(|(label, _)| label == "Grace, linus"),
        "contains matches come after"
    );
}

#[test]
fn skips_categories() {
    assert_eq!(labels("lounge").len(), 1, "voice channels have text chat");
    assert!(labels("text channels").is_empty());
}

#[test]
fn steps_through_hits() {
    let mut switcher = Switcher::new();
    switcher.refresh(&demo::cache(&Recording::demo()));
    assert!(switcher.hits.len() > 2);
    switcher.step(true);
    switcher.step(true);
    switcher.step(false);
    assert_eq!(
        switcher.chosen(),
        switcher.hits.get(1).map(|hit| hit.channel)
    );
}
