use discidium_core::Cache;
use discidium_core::model::{
    Channel, ChannelId, ChannelKind, GuildId, Overwrite, Permissions, Role, UserId,
};
use rune::{Color, Cursor, El, Icon, col, icon, row, text};

use super::{Area, area, card, choices, footer, framed, heading, input, labeled, name_in, problem};
use crate::icons;
use crate::palette::{BODY, Palette, SMALL, SMALL_STRONG};
use crate::permissions::{PERMISSIONS, Reach};
use crate::state::channels::{
    ChannelEditor, ChannelTab, MEMBER, NewChannelDialog, ROLE, Stance, has_topic, stance,
};
use crate::state::servers::Field;
use crate::state::{ClientScreen, State};
use crate::view::controls::{Tone, button, divider, note, section, strong, switch, text_button};
use crate::view::discord_color;
use crate::view::window::{self, Window, tab};

const SHOWN_MATCHES: usize = 8;

const SLOW: [(u32, &str); 14] = [
    (0, "Off"),
    (5, "5s"),
    (10, "10s"),
    (15, "15s"),
    (30, "30s"),
    (60, "1m"),
    (2 * 60, "2m"),
    (5 * 60, "5m"),
    (10 * 60, "10m"),
    (15 * 60, "15m"),
    (30 * 60, "30m"),
    (60 * 60, "1h"),
    (2 * 60 * 60, "2h"),
    (6 * 60 * 60, "6h"),
];

fn kinds(cache: &Cache, guild: GuildId) -> Vec<(ChannelKind, &'static str)> {
    let has = |feature: &str| {
        cache
            .guild(guild)
            .is_some_and(|info| info.features.iter().any(|known| known == feature))
    };
    let mut kinds = vec![(ChannelKind::Text, "Text"), (ChannelKind::Voice, "Voice")];
    if has("COMMUNITY") {
        kinds.push((ChannelKind::Forum, "Forum"));
        kinds.push((ChannelKind::Announcement, "Announcements"));
        kinds.push((ChannelKind::Stage, "Stage"));
    }
    kinds
}

fn setting(title: &str, detail: &str, control: El, p: &Palette) -> El {
    row()
        .w_full()
        .gap(16.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(strong(title, p))
                .child(note(detail, p)),
        )
        .child(control)
}

pub(super) fn create(dialog: &NewChannelDialog, client: &ClientScreen, p: &Palette) -> El {
    let category = dialog.kind == ChannelKind::Category;
    let title = if category {
        "Create a category"
    } else {
        "Create a channel"
    };
    let (kinds, parent) = {
        let cache = client.session.cache();
        (
            kinds(&cache, dialog.guild),
            dialog
                .parent
                .and_then(|parent| cache.channel(parent))
                .map(|parent| cache.channel_label(parent)),
        )
    };
    let body = card()
        .child(
            col()
                .w_full()
                .gap(2.0)
                .child(heading(title, p))
                .children(parent.map(|parent| note(&format!("In {parent}"), p))),
        )
        .children((!category).then(|| {
            labeled(
                "Type",
                choices("channel-kind", &kinds, dialog.kind, p, |s, kind| {
                    s.change_new_channel(|dialog| dialog.kind = kind);
                }),
                p,
            )
        }))
        .child(labeled(
            "Name",
            input(
                &dialog.name,
                "new-channel-name",
                "Name",
                if category {
                    "New category"
                } else {
                    "new-channel"
                },
                Field::NewName,
                p,
            )
            .on_submit(|s: &mut State, _tx| s.submit_new_channel()),
            p,
        ))
        .child(setting(
            "Private",
            "Only you and admins can see it until you let others in.",
            switch(
                "new-channel-private",
                "Private",
                dialog.private,
                p,
                |s: &mut State| {
                    s.change_new_channel(|dialog| dialog.private = !dialog.private);
                },
            ),
            p,
        ))
        .children(problem(client, p))
        .child(footer(client, "Create", Tone::Primary, p, |s| {
            s.submit_new_channel();
        }));
    framed(title, body, p)
}

fn save_row(
    key: &str,
    client: &ClientScreen,
    changed: bool,
    p: &Palette,
    save: impl Fn(&mut State) + 'static,
) -> El {
    let ready = changed && client.manage.busy.is_none();
    row().child(
        button(key, "Save changes", Tone::Primary, p)
            .opacity(if ready { 1.0 } else { 0.5 })
            .on_press(save),
    )
}

fn overview(
    client: &ClientScreen,
    cache: &Cache,
    channel: &Channel,
    editor: &ChannelEditor,
    p: &Palette,
) -> El {
    let id = channel.id;
    let mut page = col().w_full().gap(20.0).child(labeled(
        "Name",
        input(
            &editor.name,
            "channel-name",
            "Name",
            "Name",
            Field::ChannelName,
            p,
        )
        .on_submit(|s: &mut State, _tx| s.save_channel()),
        p,
    ));
    if has_topic(channel.kind) {
        let topic = area(
            &Area {
                edit: &editor.topic,
                key: "channel-topic",
                label: "Topic",
                placeholder: "Tell people what this channel is for",
                field: Field::ChannelTopic,
                rows: (2, 6),
            },
            p,
        );
        page = page.child(labeled("Topic", topic, p));
    }
    if channel.kind != ChannelKind::Category {
        let categories: Vec<(Option<ChannelId>, String)> = std::iter::once((None, "None".into()))
            .chain(
                channel
                    .guild_id
                    .into_iter()
                    .flat_map(|guild| cache.channel_entries(guild))
                    .filter(|entry| entry.channel.kind == ChannelKind::Category)
                    .map(|entry| (Some(entry.channel.id), cache.channel_label(entry.channel))),
            )
            .collect();
        let categories: Vec<(Option<ChannelId>, &str)> = categories
            .iter()
            .map(|(id, name)| (*id, name.as_str()))
            .collect();
        page = page
            .child(labeled(
                "Slow mode",
                choices("channel-slow", &SLOW, editor.slow_mode, p, |s, seconds| {
                    s.edit_channel(|editor| editor.slow_mode = seconds);
                }),
                p,
            ))
            .child(setting(
                "Age restricted",
                "Only people Discord knows are adults can open it.",
                switch(
                    "channel-age",
                    "Age restricted",
                    editor.age_restricted,
                    p,
                    |s: &mut State| {
                        s.edit_channel(|editor| editor.age_restricted = !editor.age_restricted);
                    },
                ),
                p,
            ))
            .child(labeled(
                "Category",
                choices(
                    "channel-parent",
                    &categories,
                    editor.parent,
                    p,
                    |s, parent| s.edit_channel(|editor| editor.parent = parent),
                ),
                p,
            ));
    }
    page.child(save_row(
        "save-channel",
        client,
        !editor.changes(channel).is_empty(),
        p,
        |s| s.save_channel(),
    ))
    .child(divider(p))
    .child(
        row().child(
            button("delete-channel", "Delete", Tone::Danger, p)
                .on_press(move |s: &mut State| s.delete_channel(id)),
        ),
    )
}

struct Target {
    kind: u8,
    id: u64,
    name: String,
    color: Option<Color>,
    editable: bool,
}

fn role_target(cache: &Cache, guild: GuildId, role: &Role) -> Target {
    let everyone = role.id.get() == guild.get();
    Target {
        kind: ROLE,
        id: role.id.get(),
        name: if everyone {
            "@everyone".to_owned()
        } else {
            role.name.clone()
        },
        color: (role.color != 0)
            .then(|| discord_color(role.color))
            .flatten(),
        editable: everyone || cache.can_manage_role(guild, role),
    }
}

fn member_target(cache: &Cache, guild: GuildId, user: UserId) -> Target {
    Target {
        kind: MEMBER,
        id: user.get(),
        name: name_in(cache, guild, user),
        color: None,
        editable: cache.outranks(guild, user) || !cache.is_member(guild, user),
    }
}

fn target(cache: &Cache, guild: GuildId, overwrite: &Overwrite) -> Option<Target> {
    if overwrite.kind == MEMBER {
        return Some(member_target(cache, guild, overwrite.id.cast()));
    }
    let roles = &cache.guild(guild)?.roles;
    let role = roles
        .iter()
        .find(|role| role.id.get() == overwrite.id.get())?;
    Some(role_target(cache, guild, role))
}

fn target_row(target: &Target, chosen: bool, p: &Palette) -> El {
    let (kind, id) = (target.kind, target.id);
    let glyph: &'static Icon = if kind == MEMBER {
        &icons::PERSON
    } else {
        &icons::SHIELD
    };
    row()
        .key(format!("overwrite-{id}"))
        .w_full()
        .h(34.0)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .fill(if chosen {
            p.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(target.name.clone())
        .focusable(true)
        .on_press(move |s: &mut State| s.choose_overwrite(kind, id))
        .child(icon(glyph, 14.0).color(target.color.unwrap_or(p.muted)))
        .child(
            text(target.name.as_str())
                .font(SMALL_STRONG)
                .color(p.text)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
}

fn stances(bit: Permissions, label: &str, current: Stance, enabled: bool, p: &Palette) -> El {
    let choice = |wanted: Stance, name: &str, fill: Color| {
        let chosen = current == wanted;
        let key = format!("stance-{}-{}", bit.0.trailing_zeros(), name.to_lowercase());
        let el = row()
            .key(key)
            .h(28.0)
            .px(10.0)
            .center()
            .radius(6.0)
            .fill(if chosen { fill } else { p.selected })
            .role("radio")
            .label(format!("{name} {label}"))
            .checked(chosen)
            .child(text(name.to_owned()).font(SMALL_STRONG).color(if chosen {
                Color::WHITE
            } else {
                p.muted
            }));
        if enabled {
            el.hover(p.hover)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(move |s: &mut State| s.set_stance(bit, wanted))
        } else {
            el
        }
    };
    row()
        .w_full()
        .py(6.0)
        .gap(12.0)
        .center_y()
        .opacity(if enabled { 1.0 } else { 0.5 })
        .child(
            text(label.to_owned())
                .font(BODY)
                .color(p.text)
                .wrap()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(
            row()
                .gap(4.0)
                .child(choice(Stance::Deny, "Deny", p.danger))
                .child(choice(Stance::Inherit, "Default", p.covered))
                .child(choice(Stance::Allow, "Allow", p.online)),
        )
}

const fn applies(reach: Reach, kind: ChannelKind) -> bool {
    match reach {
        Reach::Server => false,
        Reach::Everywhere => true,
        Reach::Text => kind.has_text() || kind.has_posts() || matches!(kind, ChannelKind::Category),
        Reach::Voice => matches!(
            kind,
            ChannelKind::Voice | ChannelKind::Stage | ChannelKind::Category
        ),
    }
}

fn matches(cache: &Cache, guild: GuildId, query: &str, used: &[Overwrite]) -> Vec<Target> {
    let query = query.trim().to_lowercase();
    let unused =
        |target: &Target| target.editable && !used.iter().any(|known| known.id.get() == target.id);
    let roles = cache
        .guild(guild)
        .into_iter()
        .flat_map(|info| &info.roles)
        .map(|role| role_target(cache, guild, role));
    let people = cache
        .members_named(guild, &query)
        .into_iter()
        .map(|user| member_target(cache, guild, user));
    roles
        .filter(|role| role.name.to_lowercase().contains(&query))
        .chain(people)
        .filter(unused)
        .take(SHOWN_MATCHES)
        .collect()
}

fn permissions(
    client: &ClientScreen,
    cache: &Cache,
    channel: &Channel,
    editor: &ChannelEditor,
    p: &Palette,
) -> El {
    let Some(guild) = channel.guild_id else {
        return col();
    };
    let chosen = editor.overwrite.as_ref();
    let is_chosen = |id: u64| chosen.is_some_and(|chosen| chosen.id.get() == id);
    let mut page = col()
        .w_full()
        .gap(12.0)
        .child(note(
            "Default follows the person's roles. A setting for one person wins over a setting for their role.",
            p,
        ))
        .child(
            col().w_full().gap(1.0).children(
                channel
                    .permission_overwrites
                    .iter()
                    .filter_map(|overwrite| target(cache, guild, overwrite))
                    .map(|target| target_row(&target, is_chosen(target.id), p)),
            ),
        );
    page = if editor.adding {
        page.child(input(
            &editor.search,
            "overwrite-search",
            "Find a role or person",
            "Find a role or person",
            Field::TargetSearch,
            p,
        ))
        .child(
            col().w_full().gap(1.0).children(
                matches(
                    cache,
                    guild,
                    &editor.search.text,
                    &channel.permission_overwrites,
                )
                .iter()
                .map(|target| target_row(target, false, p)),
            ),
        )
    } else {
        page.child(row().child(
            text_button("overwrite-add", "Add a role or person", p).on_press(|s: &mut State| {
                s.edit_channel(|editor| {
                    editor.adding = true;
                    editor.search.focused = true;
                });
            }),
        ))
    };
    let Some((overwrite, about)) =
        chosen.and_then(|chosen| Some((chosen, target(cache, guild, chosen)?)))
    else {
        return page;
    };
    let settable = cache.settable_permissions(channel);
    let saved = channel
        .permission_overwrites
        .iter()
        .find(|known| known.id == overwrite.id);
    page = page
        .child(divider(p))
        .child(section(&format!("What {} can do here", about.name), p));
    if !about.editable {
        page = page.child(
            text("They're at or above your highest role, so you can't change this.")
                .font(SMALL)
                .color(p.muted)
                .wrap(),
        );
    }
    page.child(
        row()
            .gap(8.0)
            .child(save_row(
                "save-overwrite",
                client,
                saved != Some(overwrite),
                p,
                |s| s.save_overwrite(),
            ))
            .children(
                (saved.is_some() && about.editable && about.id != guild.get()).then(|| {
                    button("remove-overwrite", "Remove", Tone::Secondary, p)
                        .on_press(|s: &mut State| s.remove_overwrite())
                }),
            ),
    )
    .child(
        col().w_full().children(
            PERMISSIONS
                .iter()
                .filter(|known| applies(known.reach, channel.kind))
                .map(|known| {
                    let enabled = about.editable && settable.contains(known.bit);
                    stances(
                        known.bit,
                        known.label,
                        stance(overwrite, known.bit),
                        enabled,
                        p,
                    )
                }),
        ),
    )
}

pub(super) fn page(
    client: &ClientScreen,
    channel: ChannelId,
    current: ChannelTab,
    p: &Palette,
) -> Option<El> {
    let editor = client.manage.editor.as_ref()?;
    let cache = client.session.cache();
    let info = cache.channel(channel)?;
    let powers = cache.channel_powers(info);
    let navigation = window::navigation(p)
        .child(super::pages::title(&cache.channel_label(info), p))
        .child(divider(p))
        .children(powers.edit.then(|| {
            tab(
                "channel-overview",
                "Overview",
                &icons::SETTINGS,
                current == ChannelTab::Overview,
                p,
            )
            .on_press(move |s: &mut State| s.open_channel_settings(channel, ChannelTab::Overview))
        }))
        .children(powers.permissions.then(|| {
            tab(
                "channel-permissions",
                "Permissions",
                &icons::LOCK,
                current == ChannelTab::Permissions,
                p,
            )
            .on_press(move |s: &mut State| {
                s.open_channel_settings(channel, ChannelTab::Permissions);
            })
        }));
    let (title, content) = match current {
        ChannelTab::Overview if powers.edit => {
            ("Overview", overview(client, &cache, info, editor, p))
        }
        ChannelTab::Permissions if powers.permissions => {
            ("Permissions", permissions(client, &cache, info, editor, p))
        }
        ChannelTab::Overview | ChannelTab::Permissions => (
            "Channel settings",
            note("You can't change this anymore.", p),
        ),
    };
    drop(cache);
    Some(window::view(
        &Window {
            key: "channel-settings",
            label: "Channel settings",
            title,
        },
        navigation,
        super::pages::with_problem(content, client, p),
        None,
        p,
        |s: &mut State| s.close_page(),
    ))
}
