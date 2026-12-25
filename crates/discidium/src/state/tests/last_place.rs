use super::*;
use crate::settings::{Address, Landing};
use crate::state::last_place::Arrival;

const GUILD: GuildId = GuildId::new(2000);
const RANDOM: ChannelId = ChannelId::new(2102);
const ADA: ChannelId = ChannelId::new(5000);

fn opened(dir: &tempfile::TempDir) -> Harness {
    let settings = crate::settings::Store::at(dir.path().join("settings.json"));
    let folder = Some(dir.path().to_owned());
    let recording = Recording::demo();
    let mut h = Harness::build_with(recording, None, folder, settings, Pictures::Off);
    h.frames_until(connected);
    h
}

fn landing_page(dir: &tempfile::TempDir) -> Harness {
    let mut h = opened(dir);
    h.click("open-settings");
    h.click("settings-startup");
    h
}

fn landing(dir: &tempfile::TempDir, choice: &str) -> Harness {
    let mut h = landing_page(dir);
    h.click(choice);
    h.click("close-settings");
    h
}

fn restarted(h: Harness) -> Harness {
    let mut h = h.restart();
    h.frames_until(connected);
    h
}

fn press(h: &mut Harness, key: Key) {
    let mods = Mods::default();
    h.rt.key(KeyEvent { key, mods });
    h.rt.frame(1.0 / 60.0);
}

fn place(h: &Harness) -> (Place, Option<ChannelId>) {
    let client = h.state().client().unwrap();
    (client.place, client.channel)
}

#[test]
fn it_opens_on_friends_unless_asked_to_return() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = opened(&dir);
    h.click("guild-2000");
    h.click("channel-2102");
    let h = restarted(h);
    assert_eq!(place(&h), (Place::Home, None));
    assert!(!dir.path().join("last-place.json").exists());
}

#[test]
fn it_returns_to_the_last_channel_without_marking_it_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = landing(&dir, "land-last");
    h.click("guild-2000");
    h.click("channel-2102");
    let h = restarted(h);
    assert_eq!(place(&h), (Place::Guild(GUILD), Some(RANDOM)));

    let mut h = restarted(h);
    let acks = |h: &Harness| {
        let requests = h.state().backend.replay.as_ref().unwrap().requests();
        let acks = requests.iter().filter(|asked| asked.path.ends_with("/ack"));
        acks.count()
    };
    let before = acks(&h);
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_CREATE",
        json!({"id": "9100", "channel_id": "2102", "guild_id": "2000", "content": "news",
            "type": 0, "author": {"id": "1001", "username": "ada"},
            "timestamp": "2026-12-01T00:00:00.000000+00:00"}),
    );
    h.frames_until(|rt| rt.find("msg-9100").is_some());
    let mut h = restarted(h);
    for _ in 0..10 {
        h.rt.frame(1.0 / 60.0);
    }
    assert_eq!(place(&h), (Place::Guild(GUILD), Some(RANDOM)));
    assert_eq!(acks(&h), before);

    h.click("home");
    h.click("channel-5000");
    let mut h = restarted(h);
    assert_eq!(place(&h), (Place::Home, Some(ADA)));
    h.change(|state| state.show_friends(None));
    let h = restarted(h);
    assert_eq!(place(&h), (Place::Home, None));
}

#[test]
fn a_channel_that_is_gone_gives_way_to_the_first_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = landing(&dir, "land-last");
    h.click("guild-2000");
    h.click("channel-2102");
    h.change(State::quit);
    let file = dir.path().join("last-place.json");
    let saved = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, saved.replace("2102", "2999")).unwrap();
    let h = opened(&dir);
    assert_eq!(place(&h), (Place::Guild(GUILD), Some(ChannelId::new(2101))));
}

#[test]
fn it_waits_for_a_server_that_arrives_late_unless_you_move() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = opened(&dir);
    let late = |state: &mut State| {
        let client = state.client_mut().unwrap();
        client.return_to(Address {
            guild: Some(GuildId::new(2900)),
            channel: Some(ChannelId::new(2901)),
        });
    };
    let arrive = |h: &Harness| {
        h.state().backend.replay.as_ref().unwrap().dispatch(
            "GUILD_CREATE",
            json!({"id": "2900", "properties": {"id": "2900", "name": "Late", "owner_id": "1000"},
                "roles": [{"id": "2900", "name": "@everyone", "permissions": "1024"}],
                "channels": [{"id": "2901", "type": 0, "name": "late"}]}),
        );
    };
    h.change(late);
    h.rt.frame(0.0);
    assert_eq!(place(&h), (Place::Home, None));
    h.change(|state| state.select_guild(GUILD));
    let here = place(&h);
    arrive(&h);
    h.frames_until(|rt| rt.find("guild-2900").is_some());
    assert_eq!(place(&h), here);

    h.change(State::select_home);
    h.change(late);
    h.frames_until(|rt| rt.state.client().unwrap().channel == Some(ChannelId::new(2901)));
}

#[test]
fn it_opens_the_latest_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let h = restarted(landing(&dir, "land-latest"));
    let client = h.state().client().unwrap();
    let latest = client.session.cache().private_channels()[0].id;
    assert_eq!(place(&h), (Place::Home, Some(latest)));
}

#[test]
fn it_opens_the_last_server_even_from_a_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = opened(&dir);
    h.click("guild-2000");
    h.click("channel-2102");
    h.click("home");
    h.click("channel-5000");
    h.click("open-settings");
    h.click("settings-startup");
    h.click("land-server");
    let h = restarted(restarted(h));
    assert_eq!(place(&h), (Place::Guild(GUILD), Some(RANDOM)));
}

#[test]
fn it_opens_a_place_you_choose() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = landing_page(&dir);
    h.click("land-chosen");
    assert!(h.rt.find("switcher-input").is_some());
    press(&mut h, Key::Escape);
    let client = h.state().client().unwrap();
    assert!(client.switcher.is_none() && client.settings.is_some());
    assert_eq!(h.state().settings.landing, Landing::Friends);

    h.click("land-change");
    press(&mut h, Key::Text("help".into()));
    h.frames_until(|rt| rt.find("switch-2102").is_some());
    h.click("switch-2102");
    assert_eq!(h.state().settings.landing, Landing::Chosen);
    assert_eq!(place(&h), (Place::Home, None));
    assert!(h.state().client().unwrap().settings.is_some());

    let mut h = restarted(h);
    assert_eq!(place(&h), (Place::Guild(GUILD), Some(RANDOM)));
    h.change(State::logout);
    assert!(h.state().settings.chosen_landings.is_empty());
}

#[test]
fn it_asks_where_to_go() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = restarted(landing(&dir, "land-ask"));
    h.frames_until(|rt| rt.find("switcher-input").is_some());
    press(&mut h, Key::Text("help".into()));
    h.frames_until(|rt| rt.find("switch-2102").is_some());
    press(&mut h, Key::Enter);
    assert_eq!(place(&h), (Place::Guild(GUILD), Some(RANDOM)));
}

#[test]
fn unread_mentions_come_before_the_chosen_place() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = landing(&dir, "land-ask");
    h.change(|state| state.change_settings(|settings| settings.mentions_first = true));
    let id = h.state().client().unwrap().session.id();
    let arrival = h.state().arrival(id);
    assert!(matches!(arrival, Some(Arrival::Asking)));
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_CREATE",
        json!({"id": "9200", "channel_id": "2102", "guild_id": "2000", "content": "hi <@1000>",
            "type": 0, "author": {"id": "1001", "username": "ada"},
            "mentions": [{"id": "1000", "username": "me"}],
            "timestamp": "2026-12-01T00:00:00.000000+00:00"}),
    );
    h.frames_until(|rt| {
        let client = rt.state.client().unwrap();
        client.session.cache().mentions(RANDOM) > 0
    });
    let Some(Arrival::At(to)) = h.state().arrival(id) else {
        panic!("the mention was not found");
    };
    assert_eq!(to.channel, Some(RANDOM));
}
