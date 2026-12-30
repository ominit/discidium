use super::*;

#[test]
fn keeps_unrelated_audio_and_never_captures_a_blocked_tree_through_its_parent() {
    let parents = Parents::from([(2, 1), (3, 2), (4, 1), (5, 4), (7, 6)]);
    let excluded = BTreeSet::from([2, 6]);
    assert_eq!(
        roots([1, 2, 3, 4, 5, 6, 7], &excluded, &parents),
        BTreeSet::from([4])
    );
    assert_eq!(
        roots([1, 2, 5, 7, 8], &excluded, &parents),
        BTreeSet::from([5, 8])
    );
}

#[test]
fn a_cycle_in_process_ids_never_selects_overlapping_captures() {
    let parents = Parents::from([(2, 1), (1, 2)]);
    assert_eq!(
        roots([1, 2, 3], &BTreeSet::new(), &parents),
        BTreeSet::from([3])
    );
}
