use discidium_core::model::ChannelId;
use discidium_replay::Recording;
use serde_json::json;

use super::*;
use crate::demo;

fn typed(text: &str) -> TextEdit {
    let mut edit = TextEdit::new(text);
    edit.set_caret(text.len());
    edit
}

fn labels(text: &str, channel: u64) -> Vec<String> {
    let cache = demo::cache(&Recording::demo());
    let channel = cache.channel(ChannelId::new(channel)).unwrap();
    complete(&cache, channel, &typed(text))
        .map(|completion| {
            completion
                .items
                .into_iter()
                .map(|item| item.label)
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn finds_the_word_being_typed() {
    assert_eq!(token(&typed("hi @Gr")), Some((3, 6, '@', "gr".to_owned())));
    assert_eq!(token(&typed("hi #")), Some((3, 4, '#', String::new())));
    assert_eq!(token(&typed("hi there")), None);
    assert_eq!(token(&typed("mail@x")), None);
}

#[test]
fn suggests_people_and_channels() {
    assert_eq!(labels("@gr", 2101), ["@Grace"]);
    assert_eq!(labels("@ev", 2101), ["@everyone"]);
    assert_eq!(labels("#he", 2101), ["#help"]);
    assert!(labels("@", 2101).len() > 3);
    assert_eq!(labels("@ad", 5000), ["@Ada"]);
    assert!(labels("#", 5000).is_empty());
}

#[test]
fn mention_limit_keeps_the_best_matches_and_preserves_ties() {
    let mut recipients: Vec<_> = (1..=8)
        .map(|id| json!({"id": id.to_string(), "username": format!("name{id}"), "global_name": "Renée"}))
        .collect();
    recipients.push(json!({"id": "9", "username": "née", "global_name": "Zoe"}));
    recipients.push(json!({"id": "10", "username": "ten", "global_name": "NÉE"}));
    let channel = serde_json::from_value(json!({
        "id": "50", "type": 3, "recipients": recipients
    }))
    .unwrap();
    let result = complete(&Cache::default(), &channel, &typed("@Née")).unwrap();
    let ids: Vec<_> = result.items.iter().map(|item| item.seed).collect();
    assert_eq!(ids, [10, 9, 1, 2, 3, 4, 5, 6]);
}

#[test]
fn pills_turn_back_into_tags() {
    let mut edit = typed("hey @gr");
    edit.replace_with_pill(4..7, "<@1002>", "@Grace");
    edit.insert(" look");
    assert_eq!(expand_pills(&edit), "hey <@1002> look");
}

#[test]
fn editing_turns_tags_back_into_pills() {
    let names = Names {
        user: &|_| Some("Grace".to_owned()),
        channel: &|_| Some("help".to_owned()),
        role: &|_| None,
        color: &|_| None,
        avatar: &|_| None,
        today: None,
    };
    let edit = with_pills("hi <@1002> see <#2102> <not a tag> <:wave:4>", &names);
    assert_eq!(edit.text, "hi @Grace see #help <not a tag> :wave:");
    assert_eq!(
        expand_pills(&edit),
        "hi <@1002> see <#2102> <not a tag> <:wave:4>"
    );
}

#[test]
fn suggests_emoji_after_two_letters() {
    let suggested = labels(":fe", 2101);
    assert_eq!(suggested.first().map(String::as_str), Some(":ferris:"));
    assert!(suggested.contains(&":feather:".to_owned()));
    assert!(
        !labels(":ferris", 4101).contains(&":ferris:".to_owned()),
        "other servers' emoji need Nitro"
    );
    assert!(labels(":f", 2101).is_empty());
    let cache = demo::cache(&Recording::demo());
    let channel = cache.channel(ChannelId::new(2101)).unwrap();
    let completion = complete(&cache, channel, &typed("look :ferr")).unwrap();
    assert_eq!(completion.items.first().unwrap().tag, "<:ferris:7002>");
    assert!(
        !labels(":party_parrot", 2101).contains(&":party_parrot:".to_owned()),
        "animated emoji need Nitro"
    );
}

#[test]
fn text_with_mentions_goes_in_at_the_caret() {
    let names = Names {
        user: &|_| Some("Grace".to_owned()),
        channel: &|_| None,
        role: &|_| None,
        color: &|_| None,
        avatar: &|_| None,
        today: None,
    };
    let mut edit = typed("before after");
    edit.set_caret(7);
    insert_with_pills(&mut edit, "<@1002> and <@1002> ", &names);
    assert_eq!(edit.text, "before @Grace and @Grace after");
    edit.insert("then ");
    assert_eq!(expand_pills(&edit), "before <@1002> and <@1002> then after");
}
