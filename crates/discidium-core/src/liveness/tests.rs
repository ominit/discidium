use super::*;

const MINUTE: u64 = 60 * 1000;
const START: u64 = 1_000 * MINUTE;

#[test]
fn a_session_starts_with_focus_and_lasts_while_used() {
    let liveness = Liveness::default();
    liveness.touch(START);
    assert_eq!(liveness.session_id(START), None);
    assert_eq!(liveness.app_state(), "unfocused");

    liveness.set_focused(true, START);
    assert_eq!(liveness.app_state(), "focused");
    let first = liveness.session_id(START).unwrap();
    liveness.touch(START + 29 * MINUTE);
    assert_eq!(
        liveness.session_id(START + 58 * MINUTE),
        Some(first.clone())
    );
    assert_eq!(liveness.session_id(START + 59 * MINUTE), None);

    liveness.touch(START + 59 * MINUTE);
    let second = liveness.session_id(START + 59 * MINUTE).unwrap();
    assert_ne!(first, second);
}

#[test]
fn losing_focus_keeps_the_session_until_it_expires() {
    let liveness = Liveness::default();
    liveness.set_focused(true, START);
    let id = liveness.session_id(START);
    liveness.set_focused(false, START + MINUTE);
    liveness.touch(START + 20 * MINUTE);
    assert_eq!(liveness.session_id(START + 20 * MINUTE), id);
    assert_eq!(liveness.session_id(START + 31 * MINUTE), None);
}

#[test]
fn only_real_changes_wake_the_gateway() {
    let liveness = Liveness::default();
    let mut updates = liveness.subscribe();
    liveness.set_focused(true, START);
    assert!(updates.has_changed().unwrap());
    let seen = updates.borrow_and_update().clone();
    assert!(seen.active && seen.session.is_some());
    liveness.touch(START + MINUTE);
    liveness.set_focused(true, START + MINUTE);
    assert!(!updates.has_changed().unwrap());
}
