use serde_json::{Value, json};

use super::super::tests::{event, message, user};
use super::*;

const GUILD: GuildId = GuildId::new(100);
const FORUM: ChannelId = ChannelId::new(120);
const LIST: PostList = PostList::Forum(FORUM);

fn ready(me: &str, threads: &Value) -> Event {
    event(
        "READY",
        &json!({
            "user": user(me, "me"),
            "session_id": "s",
            "guilds": [{
                "id": "100",
                "properties": {"name": "Guild"},
                "channels": [
                    {"id": "111", "type": 0, "name": "general"},
                    {"id": "120", "type": 15, "name": "help"},
                    {"id": "121", "type": 15, "name": "ideas"},
                ],
                "threads": threads,
            }],
        }),
    )
}

fn post(id: u64, last: u64) -> Value {
    json!({
        "id": id.to_string(),
        "type": 11,
        "guild_id": "100",
        "parent_id": "120",
        "name": format!("post {id}"),
        "owner_id": "2",
        "last_message_id": last.to_string(),
        "message_count": 1,
    })
}

fn found(posts: &[Value], complete: bool) -> FoundPosts {
    let parsed = posts.iter().cloned().map(serde_json::from_value);
    FoundPosts {
        threads: parsed.collect::<Result<_, _>>().unwrap(),
        members: Vec::new(),
        latest: Vec::new(),
        complete,
    }
}

fn start(cache: &mut Cache, opening: bool, now: Instant) -> bool {
    cache.start_posts(LIST, GUILD, FORUM, opening, now)
}

fn load(cache: &mut Cache, now: Instant, posts: &[Value], complete: bool) {
    assert!(start(cache, true, now));
    assert_eq!(
        cache.finish_posts(LIST, now, found(posts, complete)),
        [FORUM]
    );
}

fn shown(cache: &Cache) -> Vec<u64> {
    let posts = cache.active_threads(cache.channel(FORUM).unwrap());
    posts.iter().map(|post| post.id.get()).collect()
}

fn known(posts: &[Value]) -> (Cache, Instant) {
    let (mut cache, now) = (Cache::default(), Instant::now());
    cache.apply(&ready("1", &json!([])));
    load(&mut cache, now, posts, true);
    (cache, now)
}

#[test]
fn asks_again_only_once_the_posts_are_old() {
    let (mut cache, now) = known(&[post(130, 230)]);
    let soon = now + FRESH_FOR / 2;
    assert!(!start(&mut cache, true, soon));
    assert!(!start(&mut cache, false, soon));
    let later = now + FRESH_FOR;
    assert!(start(&mut cache, true, later));
    assert!(cache.forum_loaded(FORUM));
    assert_eq!(shown(&cache), [130]);
    assert!(!start(&mut cache, true, later + FRESH_FOR));
}

#[test]
fn a_failed_prefetch_waits_but_opening_tries_at_once() {
    let (mut cache, now) = (Cache::default(), Instant::now());
    cache.apply(&ready("1", &json!([])));
    assert!(start(&mut cache, false, now));
    assert!(cache.posts_failed(LIST, now).is_empty());
    assert!(!cache.forum_loaded(FORUM));
    assert!(!cache.forum_failed(FORUM));
    assert!(!start(&mut cache, false, now));
    assert!(start(&mut cache, true, now));
    assert_eq!(cache.posts_failed(LIST, now), [FORUM]);
    assert!(!cache.forum_loaded(FORUM));
    assert!(cache.forum_failed(FORUM));
    assert!(!start(&mut cache, false, now));
    let bytes = cache.offline_snapshot().unwrap().encode().unwrap();
    let restored = Cache::from_offline(&bytes, UserId::new(1)).unwrap();
    assert!(!restored.forum_loaded(FORUM));
    assert!(start(&mut cache, true, now));
    assert!(!cache.forum_failed(FORUM));
    cache.finish_posts(LIST, now, found(&[], true));
    assert!(cache.forum_loaded(FORUM));
    assert!(!cache.forum_failed(FORUM));
}

#[test]
fn a_failed_refresh_keeps_posts_and_allows_an_immediate_retry() {
    let (mut cache, now) = known(&[post(130, 230)]);
    let later = now + FRESH_FOR;
    assert!(start(&mut cache, true, later));
    assert_eq!(cache.posts_failed(LIST, later), [FORUM]);
    assert_eq!(shown(&cache), [130]);
    assert!(cache.forum_loaded(FORUM));
    assert!(cache.forum_failed(FORUM));
    load(&mut cache, later, &[post(131, 231)], true);
    assert!(!cache.forum_failed(FORUM));
    assert_eq!(shown(&cache), [131, 130]);
}

#[test]
fn opening_during_a_prefetch_reports_its_failure() {
    let (mut cache, now) = (Cache::default(), Instant::now());
    cache.apply(&ready("1", &json!([])));
    assert!(start(&mut cache, false, now));
    assert!(!start(&mut cache, true, now));
    assert_eq!(cache.posts_failed(LIST, now), [FORUM]);
}

#[test]
fn a_slow_answer_does_not_undo_what_happened_since() {
    let (mut cache, now) = known(&[post(130, 230), post(131, 231), post(132, 232)]);
    let later = now + FRESH_FOR;
    assert!(start(&mut cache, true, later));
    let mut renamed = post(130, 230);
    renamed["name"] = json!("renamed");
    cache.apply(&event("THREAD_UPDATE", &renamed));
    cache.apply(&event("THREAD_DELETE", &post(131, 231)));
    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("240", "132", &user("2", "ada"), "news"),
    ));
    let mut retagged = post(132, 232);
    retagged["name"] = json!("retagged");
    let answer = [post(130, 230), post(131, 231), retagged];
    cache.finish_posts(LIST, later, found(&answer, true));
    assert_eq!(shown(&cache), [132, 130]);
    let name = |id| cache.channel(ChannelId::new(id)).unwrap().name.clone();
    assert_eq!(name(130).as_deref(), Some("renamed"));
    assert_eq!(name(132).as_deref(), Some("retagged"));
    let busy = cache.channel(ChannelId::new(132)).unwrap();
    assert_eq!(busy.last_message_id, Some(MessageId::new(240)));
    assert_eq!(busy.message_count, Some(2));
}

#[test]
fn posts_stay_through_a_reconnect_until_the_next_answer() {
    let (mut cache, now) = known(&[post(130, 230), post(131, 231), post(132, 232)]);
    let ada = serde_json::from_value(user("2", "ada")).unwrap();
    cache.users.insert(UserId::new(2), ada);
    cache.apply(&ready("1", &json!([])));
    assert!(cache.forum_loaded(FORUM));
    assert_eq!(shown(&cache), [132, 131, 130]);
    assert!(cache.user(UserId::new(2)).is_some());
    cache.apply(&event("THREAD_UPDATE", &post(131, 233)));
    load(&mut cache, now, &[post(130, 230)], true);
    assert_eq!(shown(&cache), [131, 130]);
}

#[test]
fn a_partial_answer_keeps_the_posts_below_it() {
    let (mut cache, now) = known(&[post(130, 230), post(131, 231), post(132, 232)]);
    cache.apply(&ready("1", &json!([])));
    load(&mut cache, now, &[post(133, 233), post(131, 231)], false);
    assert_eq!(shown(&cache), [133, 131, 130]);
}

#[test]
fn a_joined_post_that_ended_while_away_is_dropped() {
    let (mut cache, _) = known(&[post(130, 230), post(131, 231)]);
    for id in [130, 131] {
        cache.joined_threads.insert(ChannelId::new(id));
    }
    cache.apply(&ready("1", &json!([post(131, 231)])));
    assert_eq!(shown(&cache), [131]);
}

#[test]
fn an_answer_from_before_a_reconnect_is_ignored() {
    let (mut cache, now) = known(&[post(130, 230)]);
    let later = now + FRESH_FOR;
    assert!(start(&mut cache, true, later));
    cache.apply(&ready("1", &json!([])));
    assert!(start(&mut cache, true, later + FRESH_FOR));
    let late = cache.finish_posts(LIST, later, found(&[], true));
    assert!(late.is_empty());
    assert_eq!(shown(&cache), [130]);
}

#[test]
fn another_account_starts_without_posts() {
    let (mut cache, _) = known(&[post(130, 230)]);
    cache.apply(&ready("9", &json!([])));
    assert!(!cache.forum_loaded(FORUM));
    assert!(shown(&cache).is_empty());
}

#[test]
fn a_server_that_comes_back_keeps_its_posts() {
    let (mut cache, now) = known(&[post(130, 230)]);
    let guild = json!({
        "id": "100",
        "name": "Guild",
        "channels": [{"id": "120", "type": 15, "name": "help"}],
    });
    cache.apply(&event("GUILD_CREATE", &guild));
    assert_eq!(shown(&cache), [130]);
    assert!(start(&mut cache, true, now));
    cache.apply(&event("GUILD_DELETE", &json!({"id": "100"})));
    assert!(!cache.forum_loaded(FORUM));
    cache.finish_posts(LIST, now, found(&[post(130, 230)], true));
    assert!(cache.channel(ChannelId::new(130)).is_none());
}

#[test]
fn a_hidden_forum_loses_its_posts_after_a_reconnect() {
    let (mut cache, now) = known(&[post(130, 230)]);
    let list = PostList::Guild(GUILD);
    assert!(cache.start_posts(list, GUILD, FORUM, true, now));
    cache.finish_posts(list, now, found(&[post(130, 230)], true));
    let hidden = json!({
        "user": user("1", "me"),
        "session_id": "s",
        "guilds": [{
            "id": "100",
            "properties": {"name": "Guild", "owner_id": "2"},
            "roles": [{"id": "100", "name": "@everyone", "permissions": "0"}],
            "channels": [{"id": "120", "type": 15, "name": "help"}],
        }],
        "merged_members": [[{"user_id": "1", "roles": []}]],
    });
    cache.apply(&event("READY", &hidden));
    assert!(!cache.can_view(cache.channel(FORUM).unwrap()));
    assert!(!cache.forum_loaded(FORUM));
    assert!(shown(&cache).is_empty());
}

#[test]
fn a_server_wide_answer_covers_every_forum() {
    let (mut cache, now) = (Cache::default(), Instant::now());
    cache.apply(&ready("1", &json!([])));
    let (list, other) = (PostList::Guild(GUILD), ChannelId::new(121));
    assert!(cache.start_posts(list, GUILD, FORUM, false, now));
    assert!(!cache.start_posts(list, GUILD, other, true, now));
    let answered = cache.finish_posts(list, now, found(&[post(130, 230)], true));
    assert_eq!(answered, [FORUM, other]);
    assert!(cache.forum_loaded(FORUM) && cache.forum_loaded(other));
    assert_eq!(shown(&cache), [130]);
}

#[test]
fn offline_forums_keep_posts_but_not_an_unfinished_refresh() {
    let (mut cache, now) = known(&[post(130, 230)]);
    let other = ChannelId::new(121);
    let later = now + FRESH_FOR;
    assert!(start(&mut cache, true, later));
    assert!(cache.start_posts(PostList::Forum(other), GUILD, other, true, later));

    let bytes = cache.offline_snapshot().unwrap().encode().unwrap();
    let mut restored = Cache::from_offline(&bytes, UserId::new(1)).unwrap();
    assert!(restored.forum_loaded(FORUM));
    assert!(!restored.forum_loaded(other));
    let stale = restored.finish_posts(LIST, later, found(&[post(131, 231)], true));
    assert!(stale.is_empty());
    assert_eq!(shown(&restored), [130]);
    assert!(start(&mut restored, true, later));

    restored.apply(&ready("1", &json!([])));
    assert_eq!(shown(&restored), [130]);
    load(&mut restored, later, &[], true);
    assert!(shown(&restored).is_empty());
}

#[test]
fn an_empty_server_wide_list_stays_loaded_until_access_changes() {
    let (mut cache, now) = (Cache::default(), Instant::now());
    cache.apply(&ready("1", &json!([])));
    let list = PostList::Guild(GUILD);
    assert!(cache.start_posts(list, GUILD, FORUM, true, now));
    cache.finish_posts(list, now, found(&[], true));

    let bytes = serde_json::to_vec(&cache.forums.saved()).unwrap();
    cache.forums = serde_json::from_slice::<SavedForums>(&bytes)
        .unwrap()
        .restore();
    assert!(cache.forum_loaded(FORUM));
    assert!(cache.forum_loaded(ChannelId::new(121)));
    assert!(cache.start_posts(list, GUILD, FORUM, true, now));
    cache.apply(&event("GUILD_DELETE", &json!({"id":"100"})));
    assert!(cache.forums.saved().0.is_empty());
}
