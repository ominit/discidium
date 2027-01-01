use discidium_core::ConnectionState;
use rune::{Cursor, El, Icon, col, row, text};

use super::{PANEL, music};
use crate::icons;
use crate::palette::{ENTRY, Palette, SMALL_STRONG, TICKING, TIME};
use crate::snapshot::Playing;
use crate::state::stage::Spotted;
use crate::state::{ClientScreen, Popover, SettingsPage, State};
use crate::view::controls::{Face, Ring, face, icon_button};
use crate::view::{artwork, call, voice_panel};

const TOOL: f32 = 32.0;
const TOOL_GAP: f32 = 2.0;
const MARGIN: f32 = 8.0;
const PICTURE: f32 = 32.0;
const PICTURE_PAD: f32 = 5.0;
const NAME_GAP: f32 = 8.0;
const NARROWEST_NAME: f32 = 28.0;

pub(super) fn view(s: &State, client: &ClientScreen, width: f32, p: &Palette) -> El {
    col().key("dock").w_full().px(MARGIN).pb(MARGIN).child(
        col()
            .key("user-panel")
            .w_full()
            .radius(10.0)
            .clip_rounded(10.0)
            .fill(p.dock)
            .border(1.0, p.separator)
            .children(game_strip(s, p))
            .children(voice_panel::view(s, p))
            .children(music::view(s, p))
            .child(user_panel(s, client, width - 2.0 * MARGIN, p).key("panel-line")),
    )
}

fn game_strip(s: &State, p: &Palette) -> Option<El> {
    let (game, since) = s.games.playing()?;
    let playing = Playing::game(game, since);
    let sharing = s.settings.share_games;
    let glyph = if sharing {
        &icons::EYE
    } else {
        &icons::EYE_OFF
    };
    let clock = s.games.clock();
    Some(
        row()
            .key("game-strip")
            .w_full()
            .padding(8.0)
            .gap(8.0)
            .center_y()
            .fill(p.dock_lit)
            .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
            .child(artwork::local_game(&playing, s, 36.0, p))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .child(
                        text(playing.name)
                            .role("text")
                            .label(format!("Playing {}", game.name))
                            .font(ENTRY)
                            .color(p.heading)
                            .truncate(),
                    )
                    .child(
                        text(clock.get().to_string())
                            .key("game-time")
                            .font(TICKING)
                            .color(p.muted)
                            .truncate()
                            .live_text_reflow(clock),
                    ),
            )
            .child(game_switch("share-game-activity", sharing, glyph, p)),
    )
}

fn game_switch(key: &str, sharing: bool, glyph: &'static Icon, p: &Palette) -> El {
    icon_button(key, "Share game activity", glyph, TOOL, p)
        .role("switch")
        .checked(sharing)
        .help(if sharing {
            "Stop sharing game activity"
        } else {
            "Share game activity"
        })
        .help_above()
        .on_press(|s: &mut State| {
            s.change_settings(|settings| settings.share_games = !settings.share_games)
        })
}

fn name_fits(width: f32, tools: usize) -> bool {
    let picture = 3.0f32.mul_add(PICTURE_PAD, PICTURE) + NAME_GAP;
    let tools = (tools as f32).mul_add(TOOL + TOOL_GAP, MARGIN);
    width - picture - tools >= NARROWEST_NAME
}

fn user_panel(s: &State, client: &ClientScreen, width: f32, p: &Palette) -> El {
    let (name, initials, seed) = client.snapshot.me.as_ref().map_or_else(
        || ("Connecting".to_owned(), String::new(), 0),
        |me| (me.name.clone(), me.initials.clone(), me.id.get()),
    );
    let status = client.session.presence().status;
    let detail = match &client.connection {
        ConnectionState::Connecting => "Connecting",
        ConnectionState::Connected => client
            .snapshot
            .custom_status
            .as_deref()
            .unwrap_or_else(|| crate::format::status_label(status)),
        ConnectionState::Reconnecting { .. } => "Reconnecting",
        ConnectionState::Failed { reason } => reason,
    };
    let image = client
        .snapshot
        .me
        .as_ref()
        .and_then(|me| me.avatar.as_deref())
        .and_then(|url| s.images.get(url));
    let me = row()
        .key("status-picker")
        .h(2.0f32.mul_add(PICTURE_PAD, PICTURE))
        .px(PICTURE_PAD)
        .gap(NAME_GAP)
        .center_y()
        .radius(8.0)
        .hover_group()
        .hover(p.dock_hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label("Your account")
        .focusable(true)
        .on_press(|s: &mut State| s.toggle_user_card())
        .child(face(
            &Face {
                initials: &initials,
                seed,
                image,
                status: Some(status),
            },
            PICTURE,
            Ring {
                rest: p.dock,
                hovered: p.dock_hover,
            },
            p,
        ));
    let pinned = s.call_screen.ping == Popover::Open;
    let game = s.settings.game_button.then(|| {
        let sharing = s.settings.share_games;
        let glyph = if sharing {
            &icons::CONSOLE
        } else {
            &icons::CONSOLE_OFF
        };
        game_switch("game-activity", sharing, glyph, p)
    });
    let tools: Vec<El> = game
        .into_iter()
        .chain([
            call::microphone(s, Spotted::Panel, TOOL, p).modal_exempt(pinned),
            call::headphones(s, Spotted::Panel, TOOL, p).modal_exempt(pinned),
            icon_button("open-settings", "Settings", &icons::SETTINGS, TOOL, p)
                .on_press(|s: &mut State| s.show_settings(Some(SettingsPage::Account))),
        ])
        .collect();
    let me = if name_fits(width, tools.len()) {
        me.grow(1.0).shrink().min_w(0.0).child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(name)
                        .font(SMALL_STRONG)
                        .color(p.heading)
                        .truncate_fade(),
                )
                .child(
                    text(detail)
                        .key("connection")
                        .font(TIME)
                        .color(p.muted)
                        .truncate_fade(),
                ),
        )
    } else {
        me
    };
    row()
        .w_full()
        .h(PANEL)
        .pl(PICTURE_PAD)
        .pr(MARGIN)
        .gap(TOOL_GAP)
        .center_y()
        .justify_between()
        .child(me)
        .child(row().gap(TOOL_GAP).children(tools))
}

#[cfg(test)]
mod tests;
