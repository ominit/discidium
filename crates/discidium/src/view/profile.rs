mod activity;
mod connections;
mod full;
mod menu;
pub(super) mod own;
mod parts;

use rune::{Align, Cursor, El, ScrollSpec, Side, auto_grow, col, el, icon, row, text, text_input};

use discidium_core::model::{ChannelId, RelationshipKind, UserId};

use self::parts::{Skin, Stage};
use super::controls::{Tone, button, note, popover, slider, text_button, with_mentions};
use crate::icons;
use crate::palette::{DETAIL, Palette, SMALL};
use crate::snapshot::{Playing, ProfileView};
use crate::state::profile::{Delivery, OpenProfile, Origin};
use crate::state::{ClientScreen, Pressed, State};

const WIDTH: f32 = 300.0;
const TALLEST: f32 = 700.0;
const GAP: f32 = 8.0;
const ROLES: usize = 12;

#[derive(Clone, Copy)]
pub struct Around {
    pub short: bool,
    pub members: Option<[f32; 4]>,
    pub caret: Option<[f32; 4]>,
}

pub fn view(s: &State, client: &ClientScreen, around: Around, p: &Palette) -> Vec<El> {
    let (Some(open), Some(shown)) = (&client.profile, &client.snapshot.profile) else {
        return Vec::new();
    };
    let mut profile = shown.clone();
    if profile.own {
        describe_self(&mut profile, s, client);
    }
    let platforms = s.settings.platform_indicators;
    let mut layers = Vec::new();
    match open.full {
        Some(tab) => {
            let note = super::note::block(client, p);
            let stage = if around.short {
                Stage::Short
            } else {
                Stage::Full
            };
            layers.push(full::view(
                &profile, tab, note, platforms, stage, &s.images, p,
            ));
        }
        None => layers.extend(place(
            card(s, client, &profile, open, p),
            &open.from,
            around,
        )),
    }
    if open.menu {
        layers.push(menu::view(&profile, open.full.is_some(), p));
    }
    layers
}

fn describe_self(profile: &mut ProfileView, s: &State, client: &ClientScreen) {
    profile.status = Some(client.session.presence().status);
    profile
        .custom_status
        .clone_from(&client.snapshot.custom_status);
    profile.playing = s
        .games
        .playing()
        .filter(|_| s.settings.share_games)
        .map(|(game, since)| Playing::game(game, since))
        .into_iter()
        .collect();
}

fn watch(id: UserId, channel: ChannelId, p: &Palette) -> El {
    button("profile-watch", "Watch stream", Tone::Primary, p)
        .w_full()
        .on_press(move |s: &mut State| s.watch_stream(channel, id))
}

fn volume(s: &State, client: &ClientScreen, profile: &ProfileView) -> Option<u16> {
    let (_, call) = s.call().filter(|_| !profile.own)?;
    let cache = client.session.cache();
    let heard = cache
        .voice_members(cache.channel(call.channel)?)
        .into_iter()
        .any(|state| state.user_id == profile.id);
    drop(cache);
    heard.then(|| s.volume_of(profile.id))
}

fn place(card: El, from: &Origin, around: Around) -> Option<El> {
    let placed = match (from, around.members) {
        (Origin::MemberList(Pressed([_, top, ..])), Some([left, _, width, _])) => {
            let (edge, side) = if left < WIDTH + GAP {
                (left + width, Side::Right)
            } else {
                (left, Side::Left)
            };
            card.anchored_rect_fit([edge, *top, 0.0, 0.0], side, Align::Start, GAP)
                .anchored_flip(false)
        }
        (Origin::Pressed(Pressed(rect)) | Origin::MemberList(Pressed(rect)), _) => {
            card.anchored_rect_fit(*rect, Side::Right, Align::Start, GAP)
        }
        (Origin::MessageBox(mention), _) => {
            if around.caret.is_some() {
                mention.set(around.caret);
            }
            card.anchored_rect_fit(mention.get()?, Side::Top, Align::Start, GAP)
        }
    };
    Some(placed.anchored_flip_align(false))
}

fn card(
    s: &State,
    client: &ClientScreen,
    profile: &ProfileView,
    open: &OpenProfile,
    p: &Palette,
) -> El {
    let images = &s.images;
    let platforms = s.settings.platform_indicators;
    let skin = Skin::of(profile, p.popover);
    let mut body = col()
        .w_full()
        .px(16.0)
        .pt(12.0)
        .pb(if profile.can_message { 8.0 } else { 16.0 })
        .gap(16.0)
        .child(
            col()
                .key("profile-names")
                .w_full()
                .gap(8.0)
                .child(parts::name(profile, Stage::Card, platforms, images, p))
                .child(parts::handle(profile, images, p)),
        )
        .children(parts::mutual_line(profile, skin, images, p))
        .children(request(profile, p))
        .children(
            s.stream_of(profile.id)
                .map(|channel| watch(profile.id, channel, p)),
        );
    if let Some(playing) = profile.playing.first() {
        body = body.child(activity::view(0, playing, images, p));
    }
    if let Some(volume) = volume(s, client, profile) {
        body = body.child(call_volume(profile, volume, p));
    }
    if !profile.roles.is_empty() {
        body = body.child(parts::block(
            "Roles",
            parts::roles(profile, Some(ROLES), p),
            p,
        ));
    }
    if let Some(bio) = &profile.bio {
        body = body.child(parts::block(
            "About me",
            super::message::small_rendered(bio, images, p),
            p,
        ));
    }
    body = body.children(super::note::block(client, p));
    let card = popover("profile", p)
        .w(WIDTH)
        .max_h(TALLEST)
        .clip_rounded(10.0)
        .role("dialog")
        .label(format!("{}'s profile", profile.name))
        .modal(true, |s: &mut State| s.close_profile())
        .modal_secondary_repost(true)
        .child(
            col()
                .key("profile-scroll")
                .w_full()
                .clip_corners(Stage::Card.corners())
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(parts::header(
                    profile,
                    Stage::Card,
                    skin,
                    parts::status_bubble(profile, p),
                    images,
                    p,
                ))
                .child(body),
        )
        .child(parts::more_button(p).pin(None, Some(10.0), Some(12.0), None));
    skin.paint(if profile.can_message {
        card.child(message_box(s, profile, open, p))
    } else {
        card
    })
}

fn request(profile: &ProfileView, p: &Palette) -> Option<El> {
    let id = profile.id;
    (profile.relationship == Some(RelationshipKind::Incoming)).then(|| {
        button("profile-accept", "Accept friend request", Tone::Primary, p)
            .w_full()
            .on_press(move |s: &mut State| s.accept_friend(id))
    })
}

fn call_volume(profile: &ProfileView, volume: u16, p: &Palette) -> El {
    let id = profile.id;
    parts::block(
        "Call volume",
        slider(
            "profile-volume".to_owned(),
            "Call volume",
            volume,
            200,
            p,
            move |s: &mut State, volume| s.set_volume(id, volume),
        ),
        p,
    )
}

fn message_box(s: &State, profile: &ProfileView, open: &OpenProfile, p: &Palette) -> El {
    let id = profile.id;
    let hint = format!("Message @{}", profile.name);
    let field = text_input(&open.message, DETAIL)
        .key("profile-message")
        .label(hint.clone())
        .placeholder(hint, p.faint)
        .color(p.text)
        .w_full()
        .on_edit(|s: &mut State| s.profile_message())
        .on_submit(|s: &mut State, _tx| s.send_from_profile());
    let field = with_mentions(field, &open.message, s, p);
    let status = match &open.delivery {
        Delivery::Idle => None,
        Delivery::Sending => Some(note("Sending", p)),
        Delivery::Sent => Some(
            row()
                .w_full()
                .justify_between()
                .child(note("Message sent", p))
                .child(
                    text_button("profile-open-chat", "Open chat", p)
                        .on_press(move |s: &mut State| s.open_dm(id)),
                ),
        ),
        Delivery::Failed(error) => Some(
            text(error.as_str())
                .font(SMALL)
                .color(p.danger_text)
                .wrap_anywhere(),
        ),
    };
    col()
        .w_full()
        .px(16.0)
        .pt(8.0)
        .pb(16.0)
        .gap(6.0)
        .child(
            row()
                .key("profile-message-box")
                .w_full()
                .min_h(45.0)
                .pl(15.0)
                .pr(8.0)
                .gap(8.0)
                .items_end()
                .radius(8.0)
                .fill(p.scrim.alpha(0.12))
                .border(1.0, p.outline)
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .py(12.5)
                        .child(auto_grow(field, 1, 5)),
                )
                .child(
                    el().py(6.0).child(
                        el().key("profile-emoji")
                            .size(32.0, 32.0)
                            .radius(8.0)
                            .center()
                            .hover(p.hover)
                            .press(p.selected)
                            .hover_group()
                            .cursor(Cursor::Pointer)
                            .role("button")
                            .label("Emoji")
                            .help("Emoji")
                            .focusable(true)
                            .on_press(|s: &mut State| s.pick_profile_emoji())
                            .child(
                                icon(&icons::EMOJI_SOLID, 20.0)
                                    .color(p.muted)
                                    .group_color(p.heading),
                            ),
                    ),
                ),
        )
        .children(status)
}
