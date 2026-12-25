use serde_json::json;

use super::*;

fn cache() -> Cache {
    let raw = RawValue::from_string(
        json!({
            "id": "1",
            "channels": [
                { "id": "10", "type": 4, "position": 0 },
                { "id": "20", "type": 4, "position": 1,
                  "permission_overwrites": [{ "id": "1", "type": 0, "allow": "0", "deny": "1024" }] },
                { "id": "11", "type": 0, "position": 0, "parent_id": "10" },
                { "id": "12", "type": 5, "position": 1, "parent_id": "10",
                  "permission_overwrites": [{ "id": "9", "type": 1, "allow": "1024", "deny": "0" }] },
                { "id": "13", "type": 15, "position": 2, "parent_id": "10" },
                { "id": "14", "type": 2, "position": 0, "parent_id": "10" },
                { "id": "21", "type": 0, "position": 0, "parent_id": "20" },
                { "id": "22", "type": 0, "position": 1, "parent_id": "20",
                  "permission_overwrites": [
                    { "id": "9", "type": 1, "allow": "0", "deny": "0" },
                    { "id": "1", "type": 0, "allow": "0", "deny": "1024" },
                  ] },
            ],
        })
        .to_string(),
    )
    .unwrap();
    let mut cache = Cache::default();
    cache.apply(&Event::parse("GUILD_CREATE", &raw).unwrap());
    cache
}

fn order(cache: &Cache, dragged: u64, onto: u64) -> Vec<u64> {
    let places = cache.arrange(ChannelMove {
        dragged: ChannelId::new(dragged),
        onto: ChannelId::new(onto),
    });
    for (place, position) in places.iter().zip(0..) {
        assert_eq!(place.position, position);
    }
    places.iter().map(|place| place.channel.get()).collect()
}

fn moved(cache: &Cache, dragged: u64, onto: u64) -> Option<(Option<u64>, bool)> {
    cache
        .arrange(ChannelMove {
            dragged: ChannelId::new(dragged),
            onto: ChannelId::new(onto),
        })
        .into_iter()
        .find(|place| place.channel.get() == dragged)?
        .moved_to
        .map(|to| (to.parent.map(ChannelId::get), to.sync))
}

#[test]
fn a_dragged_channel_takes_the_spot_it_lands_on() {
    let cache = cache();
    assert_eq!(order(&cache, 11, 13), [12, 13, 11]);
    assert_eq!(order(&cache, 13, 11), [13, 11, 12]);
    assert_eq!(moved(&cache, 13, 11), None);
}

#[test]
fn landing_in_another_category_moves_it_there() {
    let cache = cache();
    assert_eq!(order(&cache, 11, 22), [21, 11, 22]);
    assert_eq!(moved(&cache, 11, 22), Some((Some(20), true)));
    assert_eq!(moved(&cache, 12, 22), Some((Some(20), false)));
    assert_eq!(order(&cache, 22, 10), [22, 11, 12, 13]);
    assert_eq!(moved(&cache, 22, 10), Some((Some(10), true)));
}

#[test]
fn text_and_voice_keep_their_own_order() {
    let cache = cache();
    assert_eq!(order(&cache, 21, 14), [11, 12, 13, 21]);
    assert_eq!(order(&cache, 14, 21), [14]);
}

#[test]
fn categories_swap_with_the_category_under_the_pointer() {
    let cache = cache();
    assert_eq!(order(&cache, 20, 12), [20, 10]);
    assert_eq!(order(&cache, 10, 20), [20, 10]);
}

#[test]
fn going_nowhere_changes_nothing() {
    let cache = cache();
    assert!(order(&cache, 11, 11).is_empty());
    assert!(order(&cache, 11, 10).is_empty());
    assert!(order(&cache, 10, 11).is_empty());
}
