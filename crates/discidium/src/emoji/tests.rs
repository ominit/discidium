use discidium_replay::Recording;

use super::*;

fn panel(query: &str) -> Panel {
    let cache = crate::demo::cache(&Recording::demo());
    let mut panel = Panel::new(
        Purpose::Compose,
        Tab::Emoji,
        Some(GuildId::new(2000)),
        &cache,
    );
    panel.query = TextEdit::new(query);
    panel.refresh(&cache);
    panel
}

#[test]
fn every_group_is_listed_and_rows_fit() {
    let panel = panel("");
    let headings = panel
        .rows
        .iter()
        .filter(|row| matches!(row, Row::Heading(_)))
        .count();
    assert!(headings >= 9, "{headings}");
    assert!(panel.rows.iter().all(|row| match row {
        Row::Choices(choices) => !choices.is_empty() && choices.len() <= COLUMNS,
        Row::Heading(title) => !title.is_empty(),
    }));
}

#[test]
fn exact_names_come_first() {
    assert_eq!(panel(":fire:").first().unwrap().tag, "🔥");
    assert_eq!(panel("thumbs up").first().unwrap().tag, "👍");
    assert!(panel("no such emoji exists").first().is_none());
}
