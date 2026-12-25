use super::*;

fn id(token: &str) -> Option<UserId> {
    let account = Account {
        kind: AccountKind::Bot,
        token: token.to_owned(),
    };
    account.user_id()
}

#[test]
fn a_token_starts_with_its_owner() {
    assert_eq!(id("MTAwMQ.a.b"), Some(UserId::new(1001)));
    assert_eq!(id("MTAwMQ==.a.b"), Some(UserId::new(1001)));
    assert_eq!(id("replay"), None);
    assert_eq!(id(""), None);
}
