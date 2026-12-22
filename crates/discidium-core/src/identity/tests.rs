use super::*;

fn account(kind: AccountKind) -> Account {
    Account {
        kind,
        token: "secret".to_owned(),
    }
}

fn header(properties: &ClientProperties, name: &str) -> Option<String> {
    properties
        .headers(AccountKind::User, &Liveness::default())
        .unwrap()
        .into_iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value)
}

#[test]
fn user_identify_looks_like_a_browser() {
    let mut properties = ClientProperties::detect();
    properties.client_build_number = 123;
    let identify = properties
        .identify(&account(AccountKind::User), None, &Liveness::default())
        .unwrap();
    assert_eq!(identify.intents, None);
    assert!(identify.capabilities.is_some());
    assert_eq!(
        serde_json::to_string(&identify.presence).unwrap(),
        r#"{"status":"unknown","since":0,"activities":[],"afk":false}"#
    );
    assert_eq!(identify.properties["browser"], "Chrome");
    assert_eq!(identify.properties["client_build_number"], 123);
    let decoded = STANDARD
        .decode(header(&properties, "x-super-properties").unwrap())
        .unwrap();
    assert!(decoded.starts_with(br#"{"os":"#));
    let decoded: Value = serde_json::from_slice(&decoded).unwrap();
    let mut sent = identify.properties;
    for name in ["is_fast_connect", "gateway_connect_reasons"] {
        assert!(sent.as_object_mut().unwrap().remove(name).is_some());
    }
    assert_eq!(decoded, sent);
}

#[test]
fn the_installation_goes_to_both_the_api_and_the_gateway() {
    let mut properties = ClientProperties::detect();
    assert_eq!(header(&properties, "x-installation-id"), None);
    properties.installation_id = Some("123.abc".to_owned());
    assert_eq!(
        header(&properties, "x-installation-id").as_deref(),
        Some("123.abc")
    );
    let identify = properties
        .identify(&account(AccountKind::User), None, &Liveness::default())
        .unwrap();
    assert_eq!(identify.properties["installation_id"], "123.abc");
}

#[test]
fn user_headers_carry_the_locale_and_timezone() {
    let mut properties = ClientProperties::detect();
    properties.system_locale = "de-AT".to_owned();
    properties.timezone = Some("Europe/Vienna".to_owned());
    assert_eq!(
        header(&properties, "x-discord-locale").as_deref(),
        Some("de")
    );
    assert_eq!(
        header(&properties, "x-discord-timezone").as_deref(),
        Some("Europe/Vienna")
    );
    properties.timezone = None;
    assert_eq!(header(&properties, "x-discord-timezone"), None);
}

#[test]
fn bots_send_intents_and_no_browser_headers() {
    let properties = ClientProperties::detect();
    let identify = properties
        .identify(&account(AccountKind::Bot), None, &Liveness::default())
        .unwrap();
    assert_eq!(identify.capabilities, None);
    assert_eq!(
        identify.intents.map(|intents| intents & (1 << 15)),
        Some(1 << 15)
    );
    assert_eq!(identify.token, "secret");
    let headers = properties
        .headers(AccountKind::Bot, &Liveness::default())
        .unwrap();
    let names: Vec<_> = headers.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["user-agent"]);
}

#[test]
fn system_locales_become_browser_locales() {
    for (system, browser) in [
        ("en-US", Some("en-US")),
        ("pt_BR.UTF-8", Some("pt-BR")),
        ("zh-Hans-CN", Some("zh-CN")),
        ("es-419", Some("es-419")),
        ("ja", Some("ja")),
        ("C", None),
        ("POSIX", None),
        ("", None),
    ] {
        assert_eq!(browser_locale(system).as_deref(), browser, "{system}");
    }
}

#[test]
fn browser_locales_map_to_ones_discord_has() {
    for (browser, discord) in [
        ("en-GB", "en-GB"),
        ("en-AU", "en-US"),
        ("fr-CA", "fr"),
        ("nb-NO", "no"),
        ("pt-PT", "pt-BR"),
        ("sv", "sv-SE"),
        ("eo", "en-US"),
    ] {
        assert_eq!(discord_locale(browser), discord, "{browser}");
    }
}

#[test]
fn launch_ids_are_random_version_4_uuids() {
    let id = uuid(random_uuid_bits());
    let lengths: Vec<usize> = id.split('-').map(str::len).collect();
    assert_eq!(lengths, [8, 4, 4, 4, 12]);
    assert_eq!(id.chars().nth(14), Some('4'));
    assert!(matches!(id.chars().nth(19), Some('8' | '9' | 'a' | 'b')));
    assert_ne!(id, uuid(random_uuid_bits()));
}

#[test]
fn languages_fall_back_the_way_a_browser_lists_them() {
    for (locale, expected) in [
        ("en-US", "en-US,en;q=0.9"),
        ("en-GB", "en-GB,en;q=0.9"),
        ("en", "en"),
        ("de-AT", "de-AT,de;q=0.9,en-US;q=0.8,en;q=0.7"),
        ("ja", "ja,en-US;q=0.9,en;q=0.8"),
    ] {
        let mut properties = ClientProperties::detect();
        properties.system_locale = locale.to_owned();
        assert_eq!(properties.accept_language(), expected, "{locale}");
    }
}

#[test]
fn launch_signatures_report_no_client_mods() {
    for _ in 0..100 {
        let signature = ClientProperties::detect().launch_signature;
        let bits = u128::from_str_radix(&signature.replace('-', ""), 16).unwrap();
        assert_eq!(bits & !CLEAN_LAUNCH_MASK, 0, "{signature}");
        assert_eq!(signature.chars().nth(14), Some('4'));
    }
}

#[test]
fn debug_output_hides_the_token() {
    assert!(!format!("{:?}", account(AccountKind::User)).contains("secret"));
}
