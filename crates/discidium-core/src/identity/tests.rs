use super::*;

fn account(kind: AccountKind) -> Account {
    Account {
        kind,
        token: "secret".to_owned(),
    }
}

#[test]
fn user_identify_looks_like_a_browser() {
    let properties = ClientProperties::default();
    let identify = properties.identify(&account(AccountKind::User), None);
    assert_eq!(identify.intents, None);
    assert!(identify.capabilities.is_some());
    assert_eq!(identify.properties["browser"], "Chrome");
    let decoded = STANDARD.decode(properties.super_properties()).unwrap();
    let decoded: Value = serde_json::from_slice(&decoded).unwrap();
    assert_eq!(decoded, properties.user_json());
}

#[test]
fn bot_identify_sends_intents() {
    let identify = ClientProperties::default().identify(&account(AccountKind::Bot), None);
    assert_eq!(identify.capabilities, None);
    assert_eq!(
        identify.intents.map(|intents| intents & (1 << 15)),
        Some(1 << 15)
    );
    assert_eq!(identify.token, "secret");
}

#[test]
fn debug_output_hides_the_token() {
    assert!(!format!("{:?}", account(AccountKind::User)).contains("secret"));
}
