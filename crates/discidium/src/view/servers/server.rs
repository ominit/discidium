use discidium_core::Step;
use discidium_core::model::{GuildId, Role};
use rune::{Color, Cursor, El, Tx, col, el, icon, row, text};

use super::{card, footer, framed, heading, input, labeled, problem};
use crate::format::initials;
use crate::icons;
use crate::images::Images;
use crate::palette::{BODY, Palette, SMALL_STRONG};
use crate::permissions::PERMISSIONS;
use crate::state::guilds::{
    DeleteServerDialog, ICON_PT, IconChange, NewServerDialog, RoleEditor, ServerEditor, hex,
};
use crate::state::servers::Field;
use crate::state::{ClientScreen, State};
use crate::view::controls::{
    Tone, button, divider, icon_button, note, section, spinner, strong, switch,
};
use crate::view::{avatar, discord_color};

const COLORS: [u32; 20] = [
    0x1abc9c, 0x2ecc71, 0x3498db, 0x9b59b6, 0xe91e63, 0xf1c40f, 0xe67e22, 0xe74c3c, 0x95a5a6,
    0x607d8b, 0x11806a, 0x1f8b4c, 0x206694, 0x71368a, 0xad1457, 0xc27c0e, 0xa84300, 0x992d22,
    0x979c9f, 0x546e7a,
];

fn icon_row(
    name: &str,
    seed: u64,
    shown: Option<&str>,
    removable: bool,
    images: &Images,
    p: &Palette,
) -> El {
    let picture = shown.and_then(|url| images.get(url));
    row()
        .w_full()
        .gap(16.0)
        .center_y()
        .child(avatar(&initials(name), seed, ICON_PT, picture))
        .child(
            button("choose-icon", "Choose an icon", Tone::Secondary, p)
                .on_press(|s: &mut State, tx: &mut Tx| s.choose_icon(tx)),
        )
        .children(removable.then(|| {
            button("remove-icon", "Remove", Tone::Secondary, p)
                .on_press(|s: &mut State| s.remove_icon())
        }))
}

pub(super) fn create(
    dialog: &NewServerDialog,
    client: &ClientScreen,
    images: &Images,
    p: &Palette,
) -> El {
    let preview = dialog.icon.as_ref().map(|icon| icon.preview.as_str());
    let body = card()
        .child(heading("Create a server", p))
        .child(note("You can change the name and icon later.", p))
        .child(icon_row(&dialog.name.text, 0, preview, false, images, p))
        .child(labeled(
            "Name",
            input(
                &dialog.name,
                "new-server-name",
                "Name",
                "My server",
                Field::ServerName,
                p,
            )
            .on_submit(|s: &mut State, _tx| s.submit_new_server()),
            p,
        ))
        .children(problem(client, p))
        .child(footer(client, "Create", Tone::Primary, p, |s| {
            s.submit_new_server();
        }));
    framed("Create a server", body, p)
}

pub(super) fn delete(dialog: &DeleteServerDialog, client: &ClientScreen, p: &Palette) -> El {
    let name = client
        .session
        .cache()
        .guild(dialog.guild)
        .and_then(|guild| guild.name.clone())
        .unwrap_or_default();
    let title = format!("Delete {name}");
    let body = card()
        .child(heading(&title, p))
        .child(
            text("This deletes the server and everything in it for everyone. You can't undo it.")
                .font(BODY)
                .color(p.muted)
                .wrap(),
        )
        .child(labeled(
            "Type the server's name to confirm",
            input(
                &dialog.typed,
                "delete-server-name",
                "Server name",
                &name,
                Field::ServerName,
                p,
            )
            .on_submit(|s: &mut State, _tx| s.submit_delete_server()),
            p,
        ))
        .children(problem(client, p))
        .child(footer(client, "Delete server", Tone::Danger, p, |s| {
            s.submit_delete_server();
        }));
    framed(&title, body, p)
}

pub(super) fn overview(
    client: &ClientScreen,
    editor: &ServerEditor,
    images: &Images,
    p: &Palette,
) -> El {
    let guild = editor.guild;
    let (name, saved_icon, owns) = {
        let cache = client.session.cache();
        let info = cache.guild(guild);
        (
            info.and_then(|info| info.name.clone()).unwrap_or_default(),
            info.and_then(|info| info.icon_url(96)),
            cache.server_powers(guild).delete,
        )
    };
    let shown = match &editor.icon {
        IconChange::Keep => saved_icon.as_deref(),
        IconChange::Remove => None,
        IconChange::Replace(icon) => Some(icon.preview.as_str()),
    };
    let ready = !editor.changes(Some(&name)).is_empty() && client.manage.busy.is_none();
    let page = col()
        .w_full()
        .gap(20.0)
        .child(icon_row(
            &name,
            guild.get(),
            shown,
            shown.is_some(),
            images,
            p,
        ))
        .child(labeled(
            "Name",
            input(
                &editor.name,
                "server-name",
                "Name",
                "Name",
                Field::ServerName,
                p,
            )
            .on_submit(|s: &mut State, _tx| s.save_server()),
            p,
        ))
        .child(
            row().child(
                button("save-server", "Save changes", Tone::Primary, p)
                    .opacity(if ready { 1.0 } else { 0.5 })
                    .on_press(|s: &mut State| s.save_server()),
            ),
        );
    if !owns {
        return page;
    }
    page.child(divider(p)).child(
        row().child(
            button("delete-server", "Delete server", Tone::Danger, p)
                .on_press(move |s: &mut State| s.delete_server(guild)),
        ),
    )
}

fn role_name(guild: GuildId, role: &Role) -> String {
    if role.id == guild.cast() {
        "@everyone".to_owned()
    } else {
        role.name.clone()
    }
}

fn dot(color: u32, size: f32, p: &Palette) -> El {
    el().size(size, size).radius(size / 2.0).fill(
        (color != 0)
            .then(|| discord_color(color))
            .flatten()
            .unwrap_or(p.muted),
    )
}

fn role_row(guild: GuildId, role: &Role, chosen: bool, editable: bool, p: &Palette) -> El {
    let id = role.id;
    let name = role_name(guild, role);
    let entry = row()
        .key(format!("role-{id}"))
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
        .label(name.clone())
        .focusable(true)
        .on_press(move |s: &mut State| s.choose_role(guild, id))
        .child(dot(role.color, 12.0, p))
        .child(
            text(name)
                .font(SMALL_STRONG)
                .color(p.text)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    if editable {
        entry
    } else {
        entry.child(icon(&icons::LOCK, 12.0).color(p.faint))
    }
}

fn toggle(
    key: &str,
    title: &str,
    on: bool,
    enabled: bool,
    p: &Palette,
    change: impl Fn(&mut RoleEditor) + Copy + 'static,
) -> El {
    row()
        .w_full()
        .min_h(36.0)
        .gap(12.0)
        .center_y()
        .opacity(if enabled { 1.0 } else { 0.5 })
        .child(
            text(title.to_owned())
                .font(BODY)
                .color(p.text)
                .wrap()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(switch(key, title, on, p, move |s: &mut State| {
            if enabled {
                s.change_role(change);
            }
        }))
}

fn colors(editor: &RoleEditor, p: &Palette) -> El {
    let chosen = editor.chosen_color();
    col()
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .flex_wrap()
                .children(COLORS.iter().map(|color| {
                    let color = *color;
                    dot(color, 26.0, p)
                        .key(format!("role-color-{color:06x}"))
                        .center()
                        .cursor(Cursor::Pointer)
                        .hover(p.hover)
                        .role("radio")
                        .label(format!("Color {}", hex(color)))
                        .checked(chosen == Some(color))
                        .focusable(true)
                        .on_press(move |s: &mut State| {
                            s.change_role(|editor| editor.color = rune::TextEdit::new(hex(color)));
                        })
                        .children(
                            (chosen == Some(color))
                                .then(|| icon(&icons::CHECK, 14.0).color(Color::WHITE)),
                        )
                })),
        )
        .child(input(
            &editor.color,
            "role-color",
            "Color code",
            "No color. Or write one, like #5865f2",
            Field::RoleColor,
            p,
        ))
}

fn editor(client: &ClientScreen, editor: &RoleEditor, p: &Palette) -> Option<El> {
    let (guild, id) = (editor.guild, editor.role);
    let cache = client.session.cache();
    let role = cache
        .roles(guild)
        .into_iter()
        .find(|role| role.id == id)?
        .clone();
    let editable = cache.can_manage_role(guild, &role);
    let mine = cache.guild_permissions(guild);
    let steps = [Step::Up, Step::Down].map(|step| !cache.step_role(guild, id, step).is_empty());
    drop(cache);
    let everyone = id == guild.cast();
    let ready = !editor.changes(&role).is_empty() && client.manage.busy.is_none();
    let step = |key: &str, label: &str, glyph, step: Step, able: bool| {
        icon_button(key, label, glyph, 32.0, p)
            .opacity(if able { 1.0 } else { 0.4 })
            .on_press(move |s: &mut State| s.step_role(guild, id, step))
    };
    let mut page = col().w_full().gap(16.0);
    if !editable {
        page = page.child(note(
            "This role is at or above your highest one, so you can't change it.",
            p,
        ));
    } else {
        page = page.child(
            row()
                .w_full()
                .flex_wrap()
                .gap(8.0)
                .child(
                    button("save-role", "Save changes", Tone::Primary, p)
                        .opacity(if ready { 1.0 } else { 0.5 })
                        .on_press(|s: &mut State| s.save_role()),
                )
                .children((!everyone && !role.managed).then(|| {
                    button("delete-role", "Delete role", Tone::Danger, p)
                        .on_press(move |s: &mut State| s.delete_role(guild, id))
                })),
        );
    }
    if !everyone && editable {
        page = page
            .child(labeled(
                "Name",
                input(
                    &editor.name,
                    "role-name",
                    "Name",
                    "Name",
                    Field::RoleName,
                    p,
                ),
                p,
            ))
            .child(labeled("Color", colors(editor, p), p))
            .child(labeled(
                "Order",
                row()
                    .gap(4.0)
                    .center_y()
                    .child(step(
                        "role-up",
                        "Move up",
                        &icons::ARROW_UP,
                        Step::Up,
                        steps[0],
                    ))
                    .child(step(
                        "role-down",
                        "Move down",
                        &icons::ARROW_DOWN,
                        Step::Down,
                        steps[1],
                    ))
                    .child(note("Higher roles win and can manage the ones below.", p)),
                p,
            ))
            .child(toggle(
                "role-hoist",
                "Show these people separately in the member list",
                editor.hoist,
                true,
                p,
                |editor| editor.hoist = !editor.hoist,
            ))
            .child(toggle(
                "role-mentionable",
                "Let anyone mention this role",
                editor.mentionable,
                true,
                p,
                |editor| editor.mentionable = !editor.mentionable,
            ));
    }
    page = page
        .child(section("Permissions", p))
        .child(
            col()
                .w_full()
                .gap(4.0)
                .children(PERMISSIONS.iter().map(|known| {
                    let bit = known.bit;
                    toggle(
                        &format!("role-permission-{}", bit.0.trailing_zeros()),
                        known.label,
                        editor.permissions.contains(bit),
                        editable && mine.contains(bit),
                        p,
                        move |editor| editor.permissions.0 ^= bit.0,
                    )
                })),
        );
    Some(page)
}

pub(super) fn roles(client: &ClientScreen, guild: GuildId, p: &Palette) -> El {
    let open = client
        .manage
        .role
        .as_ref()
        .filter(|editor| editor.guild == guild);
    let list: Vec<El> = {
        let cache = client.session.cache();
        cache
            .roles(guild)
            .into_iter()
            .map(|role| {
                role_row(
                    guild,
                    role,
                    open.is_some_and(|open| open.role == role.id),
                    cache.can_manage_role(guild, role),
                    p,
                )
            })
            .collect()
    };
    let side = col()
        .w(170.0)
        .gap(1.0)
        .child(
            row()
                .pb(8.0)
                .gap(8.0)
                .center_y()
                .child(
                    button("new-role", "Create role", Tone::Primary, p)
                        .on_press(move |s: &mut State| s.new_role(guild)),
                )
                .children(client.manage.busy.is_some().then(|| spinner(16.0, p))),
        )
        .children(list);
    let detail = open
        .and_then(|open| editor(client, open, p))
        .unwrap_or_else(|| {
            col()
                .child(strong("Pick a role", p))
                .child(note("Its color and permissions show up here.", p))
        });
    row()
        .w_full()
        .gap(24.0)
        .items_start()
        .child(side)
        .child(col().grow(1.0).shrink().min_w(0.0).child(detail))
}
