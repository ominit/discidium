use super::*;

fn role(id: u64, bits: u64) -> Role {
    Role {
        id: RoleId::new(id),
        name: String::new(),
        permissions: Permissions(bits),
        position: 0,
        color: 0,
        hoist: false,
        managed: false,
        mentionable: false,
    }
}

fn overwrite(id: u64, kind: u8, allow: u64, deny: u64) -> Overwrite {
    Overwrite {
        id: Id::new(id),
        kind,
        allow: Permissions(allow),
        deny: Permissions(deny),
    }
}

const VIEW: u64 = 1 << 10;

#[test]
fn applies_overwrites_in_discord_order() {
    let roles = [role(1, VIEW), role(2, 0), role(3, 0)];
    let user_roles = [RoleId::new(2), RoleId::new(3)];
    let viewer = Viewer {
        guild: GuildId::new(1),
        owner: None,
        roles: &roles,
        user: UserId::new(9),
        user_roles: &user_roles,
    };
    assert!(viewer.in_channel(&[]).contains(Permissions::VIEW_CHANNEL));
    let hidden = [overwrite(1, 0, 0, VIEW)];
    assert!(
        !viewer
            .in_channel(&hidden)
            .contains(Permissions::VIEW_CHANNEL)
    );
    let role_allows = [
        overwrite(1, 0, 0, VIEW),
        overwrite(2, 0, VIEW, 0),
        overwrite(3, 0, 0, VIEW),
    ];
    assert!(
        viewer
            .in_channel(&role_allows)
            .contains(Permissions::VIEW_CHANNEL)
    );
    let member_denies = [overwrite(2, 0, VIEW, 0), overwrite(9, 1, 0, VIEW)];
    assert!(
        !viewer
            .in_channel(&member_denies)
            .contains(Permissions::VIEW_CHANNEL)
    );
}

#[test]
fn owners_and_administrators_see_everything() {
    let roles = [role(1, 0), role(2, 1 << 3)];
    let hidden = [overwrite(1, 0, 0, VIEW)];
    let admin_roles = [RoleId::new(2)];
    let admin = Viewer {
        guild: GuildId::new(1),
        owner: None,
        roles: &roles,
        user: UserId::new(9),
        user_roles: &admin_roles,
    };
    assert!(
        admin
            .in_channel(&hidden)
            .contains(Permissions::VIEW_CHANNEL)
    );
    let owner = Viewer {
        guild: GuildId::new(1),
        owner: Some(UserId::new(9)),
        roles: &roles,
        user: UserId::new(9),
        user_roles: &[],
    };
    assert!(
        owner
            .in_channel(&hidden)
            .contains(Permissions::VIEW_CHANNEL)
    );
}

#[test]
fn reads_bitfields_from_strings() {
    let bits: Permissions = serde_json::from_str("\"1071698660929\"").unwrap();
    assert_eq!(bits.0, 1_071_698_660_929);
}
