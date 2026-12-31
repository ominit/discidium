use discidium_core::model::VOICE_MESSAGE;
use discidium_replay::Recording;
use rune::HourCycle;
use serde_json::json;

use super::*;
use crate::demo;

fn message(mut extra: serde_json::Value) -> Message {
    let mut value = json!({
        "id": "9000",
        "channel_id": "2101",
        "author": {"id": "1001", "username": "ada"},
        "timestamp": "",
    });
    value
        .as_object_mut()
        .unwrap()
        .append(extra.as_object_mut().unwrap());
    serde_json::from_value(value).unwrap()
}

#[test]
fn chat_formatting_becomes_one_line_of_plain_text() {
    let cache = demo::cache(&Recording::demo());
    let today = Today::now(HourCycle::H24);
    let message = message(json!({
        "content": "# **<@&2901>**\n> [meet](https://example.org) in <#2101>\t at <t:123:t>  <a:wave:42> \n",
    }));
    let time = today.tag("123:t").unwrap().text;
    assert_eq!(
        body(&cache, &message, &today),
        format!("@Maintainer meet in #general at {time} :wave:")
    );
}

#[test]
fn spoilers_stay_hidden_across_lines_and_inside_markdown() {
    let cache = demo::cache(&Recording::demo());
    let today = Today::now(HourCycle::H24);
    let message = message(json!({
        "content": "Look **|| <@1000>\n<:secret:42> ||** and [||details||](https://example.org) here",
    }));
    assert_eq!(body(&cache, &message, &today), "Look •••• and •••• here");
    assert_eq!(hide_spoilers("Result: ||unfinished"), "Result: ••••");
}

#[test]
fn attachment_previews_hide_filenames_and_prefer_the_caption() {
    let cache = demo::cache(&Recording::demo());
    let today = Today::now(HourCycle::H24);
    let mut message = message(json!({
        "content": " \n\t",
        "attachments": [{"id": "1", "filename": "SPOILER_final.png", "content_type": "image/png", "url": ""}],
    }));
    assert_eq!(body(&cache, &message, &today), "Sent a spoiler attachment");
    message.attachments.first_mut().unwrap().filename = "photo.png".into();
    assert_eq!(body(&cache, &message, &today), "Sent an image");
    message.content = "  **Caption**  ".into();
    assert_eq!(body(&cache, &message, &today), "Caption");
}

#[test]
fn textless_messages_have_a_summary_without_private_details() {
    let audio = json!({"id": "1", "filename": "memo.ogg", "url": "", "content_type": "audio/ogg"});
    for (fields, expected) in [
        (
            json!({"flags": VOICE_MESSAGE, "attachments": [audio]}),
            "Sent a voice message",
        ),
        (json!({"attachments": [audio, audio]}), "Sent 2 attachments"),
        (
            json!({"poll": {"question": {"text": "||secret||"}}}),
            "Started a poll",
        ),
        (
            json!({"sticker_items": [{"name": "Wave"}]}),
            "Sent a sticker",
        ),
        (
            json!({"message_snapshots": [{"message": {"content": "private"}}]}),
            "Forwarded a message",
        ),
        (json!({"embeds": [{"title": "private"}]}), "Sent a message"),
    ] {
        assert_eq!(summary(&message(fields)), expected);
    }
}

#[test]
fn truncation_prefers_whole_words_and_reserves_space_for_the_ellipsis() {
    let exact = "日".repeat(BODY_LIMIT);
    assert_eq!(single_line(&exact), exact);
    let prefix = "日".repeat(BODY_LIMIT - 6);
    assert_eq!(
        single_line(&format!("{prefix} longer")),
        format!("{prefix}…")
    );
    let long = "日".repeat(BODY_LIMIT + 1);
    assert_eq!(
        single_line(&long),
        format!("{}…", "日".repeat(BODY_LIMIT - 1))
    );
}
