use super::*;

#[test]
fn reads_a_single_saved_token_from_older_versions() {
    let accounts = decode("bot", b"abc");
    assert_eq!(accounts.len(), 1);
    assert_eq!(
        accounts.first().map(|account| account.kind),
        Some(AccountKind::Bot)
    );
}

#[test]
fn round_trips_several_accounts() {
    let saved = encode(&[
        (AccountKind::User, "one".to_owned()),
        (AccountKind::Bot, "two".to_owned()),
    ]);
    let accounts = decode(LIST, &saved);
    let read: Vec<(AccountKind, &str)> = accounts
        .iter()
        .map(|account| (account.kind, account.token.as_str()))
        .collect();
    assert_eq!(
        read,
        [(AccountKind::User, "one"), (AccountKind::Bot, "two")]
    );
}
