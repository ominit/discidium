use super::*;

fn account(kind: AccountKind, token: &str, name: Option<&str>) -> SavedAccount {
    SavedAccount {
        account: Account {
            kind,
            token: token.to_owned(),
        },
        name: name.map(str::to_owned),
        picture: name.map(|name| format!("https://example.com/{name}.png")),
    }
}

#[test]
fn reads_what_older_versions_saved() {
    let single = decode("bot", b"abc");
    assert_eq!(single, [account(AccountKind::Bot, "abc", None)]);
    let nameless = decode(LIST, br#"[{"bot": false, "token": "abc"}]"#);
    assert_eq!(nameless, [account(AccountKind::User, "abc", None)]);
}

#[test]
fn round_trips_several_accounts() {
    let accounts = vec![
        account(AccountKind::User, "one", Some("Ada")),
        account(AccountKind::Bot, "two", None),
    ];
    assert_eq!(decode(LIST, &encode(accounts.clone())), accounts);
}
