use super::*;

const NOW: u64 = 1_800_000_000_000;

fn used(key: &str, used_in: UsedIn, days_ago: u64) -> EmojiUse {
    EmojiUse {
        key: key.to_owned(),
        used_in,
        at_ms: NOW - days_ago * DAY_MS,
    }
}

fn counted(uses: &[EmojiUse]) -> EmojiUses {
    let mut counted = EmojiUses::default();
    for used in uses {
        counted.track(used);
    }
    counted
}

#[test]
fn uses_lose_weight_as_they_age() {
    let weights = [0, 3, 4, 15, 16, 30, 31, 45, 46, 80, 81].map(weight);
    assert_eq!(weights, [100, 100, 70, 70, 50, 50, 30, 30, 10, 10, 1]);
}

#[test]
fn many_old_uses_can_outrank_one_new_use() {
    let mut uses = vec![used("skull", UsedIn::Message, 0)];
    uses.extend((0..4).map(|_| used("fire", UsedIn::Message, 40)));
    uses.extend((0..2).map(|_| used("wave", UsedIn::Message, 40)));
    let frequent = counted(&uses);
    assert_eq!(
        frequent.frequent(UsedIn::Message, NOW),
        ["fire", "skull", "wave"]
    );
    assert!(frequent.frequent(UsedIn::Reaction, NOW).is_empty());
}

#[test]
fn equal_uses_keep_the_order_they_were_saved_in() {
    let uses = ["b", "c", "a"].map(|key| used(key, UsedIn::Message, 1));
    assert_eq!(
        counted(&uses).frequent(UsedIn::Message, NOW),
        ["b", "c", "a"]
    );
}

#[test]
fn reactions_are_ranked_against_the_most_used_one() {
    let mut uses = Uses::default();
    for _ in 0..12 {
        uses.track(NOW);
    }
    assert_eq!((uses.total, uses.recent.len()), (12, 10));
    assert_eq!(uses.in_reactions(NOW, 12), 1000);
    let once = Uses {
        total: 1,
        recent: vec![NOW],
    };
    assert_eq!(once.in_reactions(NOW, 10), 100);
}

#[test]
fn only_the_first_42_are_shown() {
    let uses: Vec<EmojiUse> = (0..60)
        .map(|index| used(&index.to_string(), UsedIn::Message, 0))
        .collect();
    assert_eq!(counted(&uses).frequent(UsedIn::Message, NOW).len(), SHOWN);
}

#[test]
fn a_saved_change_holds_only_the_lists_that_changed() {
    let message = used("pray_tone1", UsedIn::Message, 2);
    let reaction = used("1234567890", UsedIn::Reaction, 1);
    let uses = counted(&[message.clone(), reaction.clone()]);
    let saved = uses.to_proto(std::slice::from_ref(&message), NOW);

    let (fresh, version) = EmojiUses::default().read(&saved, true).unwrap();
    assert_eq!(fresh, counted(std::slice::from_ref(&message)));
    assert_eq!(version, None);

    let known = counted(std::slice::from_ref(&reaction));
    assert_eq!(known.read(&saved, true).unwrap().0, uses);
    assert_eq!(known.read(&saved, false).unwrap().0, fresh);
}

#[test]
fn unreadable_settings_are_refused() {
    assert_eq!(EmojiUses::default().read("not base64!", false), None);
}
