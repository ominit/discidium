use super::*;

fn fixed64s(values: &[u64]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn field(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![(tag << 3) | 2, u8::try_from(body.len()).unwrap()];
    out.extend_from_slice(body);
    out
}

#[test]
fn reads_folders_from_the_settings_proto() {
    let mut folder = field(1, &fixed64s(&[11, 12]));
    folder.extend(field(2, &[0x08, 0x2a]));
    folder.extend(field(3, &field(1, b"Friends")));
    folder.extend(field(4, &[0x08, 0x80, 0x01]));
    let loose = field(1, &fixed64s(&[13]));
    let mut folders = field(1, &folder);
    folders.extend(field(1, &loose));
    let mut status = field(1, &field(1, b"online"));
    status.extend(field(2, &field(1, b"building things")));
    let mut message = field(11, &status);
    message.extend(field(14, &folders));

    let settings = UserSettings::from_proto(&STANDARD.encode(&message)).unwrap();
    assert_eq!(
        settings.folders.unwrap(),
        vec![
            GuildFolder {
                id: Some(42),
                name: Some("Friends".to_owned()),
                color: Some(128),
                guilds: vec![GuildId::new(11), GuildId::new(12)],
            },
            GuildFolder {
                id: None,
                name: None,
                color: None,
                guilds: vec![GuildId::new(13)],
            },
        ]
    );
    assert_eq!(settings.custom_status.as_deref(), Some("building things"));
}

#[test]
fn a_folder_patch_includes_flat_positions_but_not_the_settings_version() {
    let mut folder = field(1, &fixed64s(&[11, 12]));
    folder.extend(field(2, &[0x08, 0x2a]));
    let mut folders = field(1, &folder);
    folders.extend(field(1, &field(1, &fixed64s(&[13]))));
    let mut saved = field(1, &[0x18, 7]);
    saved.extend(field(14, &folders));
    let settings = UserSettings::from_proto(&STANDARD.encode(saved)).unwrap();
    assert_eq!(settings.data_version, Some(7));

    folders.extend(field(2, &fixed64s(&[11, 12, 13])));
    assert_eq!(settings.to_proto(), STANDARD.encode(field(14, &folders)));
}

#[test]
fn round_trips_through_the_proto() {
    let settings = UserSettings {
        folders: Some(vec![GuildFolder {
            id: Some(7),
            name: None,
            color: None,
            guilds: vec![GuildId::new(1), GuildId::new(2)],
        }]),
        custom_status: None,
        ..UserSettings::default()
    };
    assert_eq!(
        UserSettings::from_proto(&settings.to_proto()),
        Some(settings)
    );
}

#[test]
fn rejects_garbage() {
    assert_eq!(UserSettings::from_proto("not base64!"), None);
}

#[test]
fn reads_legacy_json_folders() {
    let legacy: LegacyUserSettings = serde_json::from_value(serde_json::json!({
        "guild_folders": [
            {"guild_ids": ["11", "12"], "id": 42, "name": "Friends", "color": 128},
            {"guild_ids": ["13"], "id": null, "name": null, "color": null},
        ],
        "custom_status": null,
    }))
    .unwrap();
    let settings = UserSettings::from(legacy);
    let folders = settings.folders.unwrap();
    assert_eq!(folders.len(), 2);
    assert_eq!(folders.first().unwrap().id, Some(42));
    assert_eq!(folders.get(1).unwrap().guilds, vec![GuildId::new(13)]);
}

#[test]
fn a_status_keeps_when_it_ends() {
    let settings = UserSettings {
        has_status: true,
        status: Some(Status::Dnd),
        status_expires_ms: Some(1_800_000_000_000),
        ..UserSettings::default()
    };
    let read = UserSettings::from_proto(&settings.to_proto()).unwrap();
    assert_eq!(read.status_expires_ms, Some(1_800_000_000_000));

    let forever = UserSettings {
        status_expires_ms: None,
        ..read
    };
    let read = UserSettings::from_proto(&forever.to_proto()).unwrap();
    assert_eq!(read.status_expires_ms, None);
}

#[test]
fn a_custom_status_keeps_its_label() {
    let mut custom = field(1, b"tea");
    custom.extend(field(6, &field(1, b"thinking")));
    let saved = STANDARD.encode(field(11, &field(2, &custom)));
    let settings = UserSettings::from_proto(&saved).unwrap();
    assert_eq!(settings.status_only().to_proto(), saved);
}

#[test]
fn changing_one_status_field_keeps_the_others() {
    let mut status = field(1, &field(1, b"dnd"));
    status.extend(field(2, &field(1, b"busy")));
    status.extend(field(3, &[0x08, 0x01]));
    let saved = STANDARD.encode(field(11, &status));

    let mut settings = UserSettings::from_proto(&saved).unwrap();
    assert_eq!(settings.status, Some(Status::Dnd));
    settings.custom_status = Some("free".to_owned());
    let mut expected = field(1, &field(1, b"dnd"));
    expected.extend(field(2, &field(1, b"free")));
    expected.extend(field(3, &[0x08, 0x01]));
    assert_eq!(
        settings.status_only().to_proto(),
        STANDARD.encode(field(11, &expected))
    );

    settings.custom_status = None;
    settings.status = Some(Status::Idle);
    let mut expected = field(1, &field(1, b"idle"));
    expected.extend(field(3, &[0x08, 0x01]));
    assert_eq!(
        settings.status_only().to_proto(),
        STANDARD.encode(field(11, &expected))
    );
}

#[test]
fn sharing_a_game_keeps_the_status_emoji_until_it_expires() {
    let mut custom = field(3, "🍃".as_bytes());
    custom.push(4 << 3 | 1);
    custom.extend(9000_u64.to_le_bytes());
    let read = |status: &[u8]| {
        UserSettings::from_proto(&STANDARD.encode(field(11, &field(2, status)))).unwrap()
    };
    let status = read(&custom);
    assert_eq!(
        status.custom_activity(1),
        Some(json!({
            "type":4, "name":"Custom Status", "emoji":{"name":"🍃"}
        }))
    );
    assert!(status.custom_activity(9000).is_none());

    let mut custom = field(1, b"reading");
    custom.push(2 << 3 | 1);
    custom.extend(42_u64.to_le_bytes());
    custom.extend(field(3, b"book"));
    assert_eq!(
        read(&custom).custom_activity(1),
        Some(json!({
            "type":4, "name":"Custom Status", "state":"reading", "emoji":{"name":"book","id":"42"}
        }))
    );
}
