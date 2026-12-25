use discidium_replay::Recording;

use super::*;

fn panel(query: &str, habits: Habits) -> Panel {
    let cache = crate::demo::cache(&Recording::demo());
    let here = Some(GuildId::new(2000));
    let mut panel = Panel::new(Purpose::Compose, habits, here, &cache);
    panel.query = TextEdit::new(query);
    panel.refresh(&cache);
    panel
}

fn best(query: &str) -> String {
    panel(query, Habits::default())
        .chosen()
        .unwrap()
        .tag
        .clone()
}

#[test]
fn servers_come_before_the_standard_categories() {
    let panel = panel("", Habits::default());
    let ids: Vec<&str> = panel
        .emoji
        .sections
        .iter()
        .map(|section| section.id.as_str())
        .collect();
    assert_eq!(ids.first(), Some(&"server-2000"), "{ids:?}");
    let categories = CATEGORIES.map(|category| category.id);
    assert!(ids.ends_with(&categories), "{ids:?}");
    let listed: usize = panel
        .emoji
        .sections
        .iter()
        .filter(|section| is_category(&section.id))
        .map(|section| section.items.len())
        .sum();
    assert_eq!(listed, all_standard().count());
}

#[test]
fn exact_names_come_first() {
    assert_eq!(best(":fire:"), "🔥");
    assert_eq!(best("thumbs up"), "👍");
    let none = panel("no such emoji exists", Habits::default());
    assert!(none.chosen().is_none());
    assert!(!none.emoji.shortcuts.is_empty());
}

#[test]
fn the_skin_tone_changes_the_emoji_that_have_one() {
    let dark = Habits {
        tone: 5,
        ..Habits::default()
    };
    let toned = panel("", dark.clone());
    assert!(toned.choice("👍🏿").is_some());
    assert!(toned.choice("👍").is_none());
    assert!(toned.choice("🔥").is_some());
    let found = panel("clap", dark);
    let clap = found.chosen().unwrap();
    assert_eq!(
        (clap.tag.as_str(), clap.names().as_str()),
        ("👏🏿", ":clap_tone5:")
    );
}

#[test]
fn an_emoji_lists_every_name_it_has() {
    let panel = panel("", Habits::default());
    let thumb = panel.choice("👍").unwrap();
    assert_eq!(thumb.names(), ":thumbsup: :+1: :thumbup: :thumbs_up:");
}
