use super::servers::{asked, fake, in_server};
use super::*;

fn mentioning(content: &str) -> Harness {
    let mut h = in_server();
    super::says(&mut h, "3900", "1001", json!({ "content": content }));
    h.frames_until(|rt| rt.find("msg-3900").is_some());
    h
}

fn press(h: &mut Harness, channel: u64) {
    h.click(&format!("channel:{channel}"));
}

fn at(state: &State) -> (Place, Option<ChannelId>) {
    let client = state.client().unwrap();
    (client.place, client.channel)
}

fn notice(h: &Harness) -> Option<&str> {
    h.state().client().unwrap().notice.as_deref()
}

const fn guild(id: u64, channel: u64) -> (Place, Option<ChannelId>) {
    (
        Place::Guild(GuildId::new(id)),
        Some(ChannelId::new(channel)),
    )
}

#[test]
fn a_mentioned_channel_opens_and_loads_its_messages() {
    let mut h = mentioning("ask in <#2102> please");
    press(&mut h, 2102);
    assert_eq!(at(h.state()), guild(2000, 2102));
    h.frames_until(|rt| rt.find("msg-3202").is_some());
    assert_eq!(notice(&h), None);
}

#[test]
fn a_channel_mentioned_from_another_server_opens_in_its_server() {
    let mut h = mentioning("over in <#4102>");
    press(&mut h, 4102);
    assert_eq!(at(h.state()), guild(4000, 4102));
}

#[test]
fn mentioned_threads_and_forums_open() {
    let mut h = mentioning("<#2110>");
    press(&mut h, 2110);
    assert_eq!(at(h.state()), guild(2000, 2110));
    h.frames_until(|rt| rt.find("msg-3102").is_some());

    let mut h = mentioning("<#2104>");
    press(&mut h, 2104);
    assert_eq!(at(h.state()), guild(2000, 2104));
}

#[test]
fn a_mentioned_voice_channel_is_shown_without_joining() {
    let mut h = mentioning("<#2201>");
    press(&mut h, 2201);
    assert_eq!(at(h.state()), guild(2000, 2201));
    assert!(h.state().call().is_none());
}

#[test]
fn an_unknown_channel_says_so_and_stays_put() {
    let mut h = mentioning("<#999>");
    press(&mut h, 999);
    assert_eq!(at(h.state()), guild(2000, 2101));
    assert_eq!(
        notice(&h),
        Some("That channel was deleted, or you don't have access to it.")
    );
    h.rt.frame(0.0);
    assert!(h.rt.find("notice").is_some());
}

#[test]
fn a_hidden_channel_says_so_and_asks_discord_for_nothing() {
    let mut h = mentioning("<#2102>");
    fake(h.state()).dispatch(
        "GUILD_ROLE_CREATE",
        json!({"guild_id": "2000", "role": {"id": "2000", "permissions": "3072"}}),
    );
    fake(h.state()).dispatch("GUILD_UPDATE", json!({"id": "2000", "owner_id": "1001"}));
    fake(h.state()).dispatch(
        "GUILD_MEMBER_UPDATE",
        json!({"guild_id": "2000", "roles": [], "user": {"id": "1000", "username": "you"}}),
    );
    fake(h.state()).dispatch(
        "CHANNEL_UPDATE",
        json!({
            "id": "2102", "type": 0, "name": "help", "guild_id": "2000", "parent_id": "2100",
            "permission_overwrites": [{"id": "2000", "type": 0, "allow": "0", "deny": "1024"}],
        }),
    );
    h.frames_until(|rt| rt.find("channel-2102").is_none());
    press(&mut h, 2102);
    assert_eq!(at(h.state()), guild(2000, 2101));
    assert_eq!(notice(&h), Some("You don't have access to that channel."));
    assert!(asked(h.state(), "GET", "/channels/2102/messages?limit=50").is_empty());
}

#[test]
fn a_mentioned_category_cannot_be_opened() {
    let mut h = mentioning("<#2100>");
    press(&mut h, 2100);
    assert_eq!(at(h.state()), guild(2000, 2101));
    assert_eq!(notice(&h), Some("That kind of channel can't be opened."));
}

#[test]
fn a_mention_inside_a_spoiler_is_revealed_before_it_opens() {
    let mut h = mentioning("||<#2102>||");
    assert!(h.rt.find("spoiler:3900").is_some());
    press(&mut h, 2102);
    assert_eq!(at(h.state()), guild(2000, 2101));
    h.frames_until(|rt| rt.find("spoiler:3900").is_none());
    h.rt.frame(1.0);
    press(&mut h, 2102);
    assert_eq!(at(h.state()), guild(2000, 2102));
}
