use discidium_core::RoleMove;
use discidium_core::model::{GuildId, Role, RoleId};
use rune::{Color, Cursor, El, Icon, Key, KeyEvent, Mods, Tx, el, icon, row, text};

use super::dot;
use crate::icons;
use crate::palette::{Palette, SMALL_STRONG};
use crate::state::{ClientScreen, State};

static GRIP: Icon = Icon::svg(
    "role-grip",
    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="currentColor">
        <circle cx="5.5" cy="3" r="1.4"/><circle cx="10.5" cy="3" r="1.4"/>
        <circle cx="5.5" cy="8" r="1.4"/><circle cx="10.5" cy="8" r="1.4"/>
        <circle cx="5.5" cy="13" r="1.4"/><circle cx="10.5" cy="13" r="1.4"/>
    </svg>"#,
);

struct DraggedRole {
    guild: GuildId,
    id: RoleId,
}

fn role_name(guild: GuildId, role: &Role) -> String {
    if role.id == guild.cast() {
        "@everyone".to_owned()
    } else {
        role.name.clone()
    }
}

fn role_row(guild: GuildId, role: &Role, chosen: bool, p: &Palette) -> El {
    let id = role.id;
    let name = role_name(guild, role);
    row()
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
        )
}

fn sortable(entry: El, guild: GuildId, role: &Role, p: &Palette) -> El {
    let id = role.id;
    entry
        .help("Drag or use Shift + Up or Down to move this role")
        .child(icon(&GRIP, 16.0).color(p.muted).cursor(Cursor::Grab))
        .on_key(move |s: &mut State, event: &KeyEvent, _tx: &mut Tx| {
            let destination = match (&event.key, event.mods) {
                (Key::Up, Mods::SHIFT) => RoleMove::Up,
                (Key::Down, Mods::SHIFT) => RoleMove::Down,
                _ => return false,
            };
            s.move_role(guild, id, destination);
            true
        })
        .drag_payload(DraggedRole { guild, id })
        .drag_preview_label(role.name.clone())
        .accepts_payload(move |s: &State, payload| {
            let Some(drag) = payload.downcast_ref::<DraggedRole>() else {
                return false;
            };
            drag.guild == guild
                && drag.id != id
                && s.client().is_some_and(|client| {
                    !client
                        .session
                        .cache()
                        .role_positions(guild, drag.id, RoleMove::Onto(id))
                        .is_empty()
                })
        })
        .on_payload_hover(move |s: &mut State, hover, _tx: &mut Tx| {
            let source = hover.downcast_ref::<DraggedRole>().filter(|_| hover.over());
            s.hover_role(source.map(|drag| (drag.id, id)));
        })
        .on_payload_drop_as(move |s: &mut State, drag: &DraggedRole, _at, _tx| {
            s.move_role(guild, drag.id, RoleMove::Onto(id));
        })
        .on_payload_drag_end(|s: &mut State, _outcome, _tx| s.hover_role(None))
}

pub(super) fn list(
    client: &ClientScreen,
    guild: GuildId,
    chosen: Option<RoleId>,
    p: &Palette,
) -> Vec<El> {
    let cache = client.session.cache();
    let roles = cache.roles(guild);
    let marker = client.manage.role_drop.and_then(|(source, target)| {
        let from = roles.iter().position(|role| role.id == source)?;
        Some((from, target))
    });
    let list = roles
        .into_iter()
        .enumerate()
        .map(|(index, role)| {
            let entry = role_row(guild, role, chosen == Some(role.id), p);
            if !cache.can_manage_role(guild, role) {
                return entry.child(icon(&icons::LOCK, 12.0).color(p.faint));
            }
            if role.managed || role.id == guild.cast() || client.manage.busy.is_some() {
                return entry;
            }
            let entry = sortable(entry, guild, role, p);
            if let Some((from, target)) = marker
                && target == role.id
            {
                entry.child(
                    el().key("role-insertion")
                        .h(2.0)
                        .radius(1.0)
                        .fill(p.accent)
                        .pin(
                            Some(0.0),
                            (index < from).then_some(0.0),
                            Some(0.0),
                            (index > from).then_some(0.0),
                        ),
                )
            } else {
                entry
            }
        })
        .collect();
    drop(cache);
    list
}
