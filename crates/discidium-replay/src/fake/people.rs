use serde_json::{Value, json};

struct Page {
    about: Value,
    here: Value,
    badges: Value,
    connections: Value,
    friends: &'static [&'static str],
    servers: usize,
}

fn page(id: &str) -> Page {
    let empty = || Page {
        about: json!({"bio": "", "pronouns": ""}),
        here: json!({"bio": "", "pronouns": ""}),
        badges: json!([]),
        connections: json!([]),
        friends: &[],
        servers: 1,
    };
    match id {
        "1001" => Page {
            about: json!({
                "bio": "Compilers, lighthouses and strong tea.\n**Ask me** about the parser rewrite. <:ferris:7002>",
                "pronouns": "she/her",
                "banner": "ada-banner",
                "accent_color": 0x5b_3f_a8,
                "theme_colors": [0x4b_2f_8a, 0xa8_3c_6b],
            }),
            here: json!({"bio": "", "pronouns": ""}),
            badges: json!([
                {"id": "premium", "description": "Subscriber since Mar 4, 2023", "icon": "badge-nitro"},
                {"id": "guild_booster_lvl3", "description": "Server boosting since Jun 1, 2024", "icon": "badge-boost"},
                {"id": "active_developer", "description": "Active Developer", "icon": "badge-developer"},
            ]),
            connections: json!([
                {"type": "github", "id": "1", "name": "ada-example", "verified": true},
                {"type": "spotify", "id": "2", "name": "Ada", "verified": true},
            ]),
            friends: &["1002", "1003", "1005"],
            servers: 2,
        },
        "1002" => Page {
            about: json!({
                "bio": "Writes **parsers** for fun.",
                "pronouns": "they/them",
                "accent_color": 0x2f_6d_7a,
            }),
            badges: json!([{"id": "early", "description": "Early Supporter", "icon": "badge-early"}]),
            connections: json!([{"type": "github", "id": "1", "name": "example"}]),
            friends: &["1001"],
            ..empty()
        },
        "1004" => Page {
            about: json!({"bio": "Answers questions about the docs. Try `/help`.", "pronouns": ""}),
            badges: json!([{"id": "bot_commands", "description": "Supports Commands", "icon": "badge-commands"}]),
            servers: 2,
            ..empty()
        },
        _ => empty(),
    }
}

fn dressed(mut user: Value, about: &Value) -> Value {
    if let Some(user) = user.as_object_mut() {
        for field in ["bio", "banner", "accent_color"] {
            user.insert(
                field.to_owned(),
                about.get(field).cloned().unwrap_or_default(),
            );
        }
    }
    user
}

pub(super) fn user(id: &str, user: Value) -> Value {
    dressed(user, &page(id).about)
}

pub(super) fn profile(
    id: &str,
    lookup: impl Fn(&str) -> Value,
    servers: &[Value],
    here: Option<&str>,
) -> Value {
    let page = page(id);
    let mut profile = json!({
        "user": dressed(lookup(id), &page.about),
        "user_profile": page.about,
        "badges": page.badges,
        "guild_badges": [],
        "mutual_guilds": servers
            .iter()
            .take(page.servers)
            .map(|server| json!({"id": server, "nick": null}))
            .collect::<Vec<_>>(),
        "mutual_friends": page.friends.iter().map(|friend| lookup(friend)).collect::<Vec<_>>(),
        "connected_accounts": page.connections,
    });
    if let (Some(guild), Some(profile)) = (here, profile.as_object_mut()) {
        let mut about = page.here;
        if let Some(about) = about.as_object_mut() {
            about.insert("guild_id".to_owned(), json!(guild));
        }
        profile.insert("guild_member_profile".to_owned(), about);
    }
    profile
}
