use discidium_core::AccountKind;
use discidium_core::model::GuildId;
use rune::{Color, Cursor, El, TextEdit, Tx, col, el, row, text, text_input};

use crate::format::initials;
use crate::images::Images;
use crate::palette::{BODY, HEADLINE, Palette, SMALL, SMALL_STRONG};
use crate::state::pictures::{Chosen, PictureFor};
use crate::state::profile_edit::{Field, LONGEST_ABOUT, ProfileEdit};
use crate::state::{ClientScreen, State};
use crate::view::controls::{Tone, button, note, section};
use crate::view::message::small_rendered;
use crate::view::{avatar, avatar_color, discord_color};

const FULL_NITRO: u8 = 2;
const CARD: f32 = 280.0;
const BANNER: f32 = 100.0;
const FACE: f32 = 80.0;
const SWATCHES: [u32; 7] = [
    0x0058_65f2,
    0x0057_f287,
    0x00fe_e75c,
    0x00eb_459e,
    0x00ed_4245,
    0x00e6_7e22,
    0x0011_806a,
];

#[derive(Clone, Copy)]
struct Allowed {
    name: bool,
    avatar: bool,
    pronouns: bool,
    about: bool,
    banner: bool,
    accent: bool,
}

impl Allowed {
    const fn new(bot: bool, nitro: bool, server: bool) -> Self {
        Self {
            name: !bot && !server,
            avatar: !server || bot || nitro,
            pronouns: !bot,
            about: !bot && (!server || nitro),
            banner: bot || nitro,
            accent: !bot && !server,
        }
    }
}

fn field(
    edit: &TextEdit,
    which: Field,
    key: &'static str,
    label: &'static str,
    hint: &str,
    p: &Palette,
) -> El {
    let input = text_input(edit, BODY)
        .key(key)
        .label(label)
        .placeholder(hint.to_owned(), p.faint)
        .color(p.text)
        .w_full()
        .padding(10.0)
        .radius(8.0)
        .fill(p.input)
        .border(1.0, p.outline)
        .on_edit(move |s: &mut State| s.profile_field(which));
    col()
        .w_full()
        .gap(6.0)
        .child(section(label, p))
        .child(if which == Field::About {
            input.min_h(88.0)
        } else {
            input
                .single_line()
                .on_submit(|s: &mut State, _tx| s.save_profile())
        })
}

fn picture_buttons(avatar: bool, removable: bool, p: &Palette) -> El {
    let (label, change, remove, wanted) = if avatar {
        (
            "Picture",
            "avatar-change",
            "avatar-remove",
            PictureFor::Avatar,
        )
    } else {
        (
            "Banner",
            "banner-change",
            "banner-remove",
            PictureFor::Banner,
        )
    };
    col().w_full().gap(6.0).child(section(label, p)).child(
        row()
            .gap(8.0)
            .child(
                button(change, "Choose a file", Tone::Secondary, p)
                    .on_press(move |s: &mut State, tx: &mut Tx| s.choose_picture(wanted, tx)),
            )
            .children(removable.then(|| {
                button(remove, "Remove", Tone::Secondary, p)
                    .on_press(move |s: &mut State| s.set_profile_picture(avatar, Some(None)))
            })),
    )
}

fn accent(edit: &ProfileEdit, p: &Palette) -> El {
    let current = edit.color();
    field(
        &edit.accent,
        Field::Accent,
        "profile-accent",
        "Accent color",
        "#5865f2",
        p,
    )
    .child(row().gap(8.0).children(SWATCHES.map(|color| {
        let label = format!("#{color:06x}");
        let chosen = current == Some(color);
        el().key(format!("swatch-{color:06x}"))
            .size(26.0, 26.0)
            .radius(6.0)
            .fill(discord_color(color).unwrap_or(p.selected))
            .border(
                2.0,
                if chosen {
                    p.heading
                } else {
                    Color::TRANSPARENT
                },
            )
            .cursor(Cursor::Pointer)
            .role("radio")
            .checked(chosen)
            .label(label.clone())
            .help(label.clone())
            .focusable(true)
            .on_press(move |s: &mut State| {
                *s.profile_field(Field::Accent) = TextEdit::new(label.clone());
            })
    })))
}

fn shown<'a>(change: &'a Option<Option<Chosen>>, saved: &'a Option<String>) -> Option<&'a str> {
    match change {
        Some(Some(chosen)) => Some(&chosen.preview),
        Some(None) => None,
        None => saved.as_deref(),
    }
}

fn preview(client: &ClientScreen, edit: &ProfileEdit, images: &Images, p: &Palette) -> Option<El> {
    let cache = client.session.cache();
    let me = cache.me()?;
    let written =
        |edit: &TextEdit| Some(edit.text.trim().to_owned()).filter(|text| !text.is_empty());
    let main = cache
        .profile(me.id, None)
        .and_then(|own| own.user_profile.as_ref());
    let on_server = edit.guild.is_some();
    let main_text = |text: Option<&String>| text.filter(|_| on_server).cloned();
    let name = if on_server {
        let guild = edit.guild?;
        cache
            .nickname(guild, me.id)
            .unwrap_or_else(|| me.display_name())
            .to_owned()
    } else {
        written(&edit.name).unwrap_or_else(|| me.username.clone())
    };
    let pronouns =
        written(&edit.pronouns).or_else(|| main_text(main.and_then(|main| main.pronouns.as_ref())));
    let about = written(&edit.about).or_else(|| main_text(main.and_then(|main| main.bio.as_ref())));
    let own_avatar = me.avatar_url(96);
    let face = shown(&edit.avatar, &edit.saved.avatar)
        .or_else(|| own_avatar.as_deref().filter(|_| on_server))
        .and_then(|url| images.get(url));
    let color = if on_server {
        me.accent_color
    } else {
        edit.color()
    };
    let banner = el().w_full().h(BANNER).fill(
        color
            .and_then(discord_color)
            .unwrap_or_else(|| avatar_color(me.id.get()).mix(p.popover, 0.45)),
    );
    let banner = match shown(&edit.banner, &edit.saved.banner).and_then(|url| images.get(url)) {
        Some(image) => banner.child(
            el().size(CARD, BANNER)
                .pixels_fit(image.pixels(), rune::SurfaceFit::Fill),
        ),
        None => banner,
    };
    let username = match pronouns.filter(|text| !text.trim().is_empty()) {
        Some(pronouns) => format!("{} ({pronouns})", me.handle()),
        None => me.handle(),
    };
    let ring = FACE + 10.0;
    Some(
        col()
            .key("profile-preview")
            .w(CARD)
            .radius(12.0)
            .clip_rounded(12.0)
            .fill(p.popover)
            .border(1.0, p.outline)
            .child(banner)
            .child(
                row().px(12.0).mt(-45.0).child(
                    el().size(ring, ring)
                        .radius(ring / 2.0)
                        .center()
                        .fill(p.popover)
                        .child(avatar(&initials(&name), me.id.get(), FACE, face)),
                ),
            )
            .child(
                col()
                    .w_full()
                    .px(16.0)
                    .pt(4.0)
                    .pb(16.0)
                    .gap(4.0)
                    .child(
                        text(name)
                            .key("preview-name")
                            .font(HEADLINE)
                            .color(p.heading)
                            .wrap_anywhere(),
                    )
                    .child(
                        text(username)
                            .key("preview-username")
                            .font(SMALL_STRONG)
                            .color(p.muted)
                            .wrap_anywhere(),
                    )
                    .children(about.filter(|text| !text.trim().is_empty()).map(|about| {
                        col()
                            .key("preview-about")
                            .w_full()
                            .pt(8.0)
                            .gap(4.0)
                            .child(section("About me", p))
                            .child(small_rendered(&crate::markdown::render(&about), images, p))
                    })),
            ),
    )
}

fn places(client: &ClientScreen, current: Option<GuildId>, p: &Palette) -> El {
    let place = |guild: Option<GuildId>, name: String| {
        let on = guild == current;
        let key = guild.map_or_else(|| "main".to_owned(), |guild| guild.to_string());
        row()
            .key(format!("profile-place-{key}"))
            .h(30.0)
            .px(12.0)
            .center_y()
            .radius(15.0)
            .fill(if on { p.accent } else { p.selected })
            .hover(p.hover)
            .cursor(Cursor::Pointer)
            .role("radio")
            .checked(on)
            .label(name.clone())
            .focusable(true)
            .on_press(move |s: &mut State| s.edit_profile_of(guild))
            .child(
                text(name)
                    .font(SMALL_STRONG)
                    .color(if on { Color::WHITE } else { p.text })
                    .truncate()
                    .max_w(180.0),
            )
    };
    row()
        .key("profile-places")
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .child(place(None, "Everywhere".to_owned()))
        .children(
            client
                .snapshot
                .guilds()
                .map(|guild| place(Some(guild.id), guild.name.clone())),
        )
}

fn fields(edit: &ProfileEdit, allowed: Allowed, p: &Palette) -> El {
    let has =
        |change: &Option<Option<Chosen>>, saved: &Option<String>| shown(change, saved).is_some();
    let server = edit.guild.is_some();
    let same = "Same as everywhere";
    let hint = |usual: &'static str| if server { same } else { usual };
    let left = LONGEST_ABOUT.saturating_sub(edit.about.text.chars().count());
    let mut list = col().grow(1.0).shrink().min_w(260.0).gap(18.0);
    if allowed.name {
        list = list.child(field(
            &edit.name,
            Field::Name,
            "profile-name",
            "Display name",
            "Shows your username when empty",
            p,
        ));
    }
    if allowed.pronouns {
        list = list.child(field(
            &edit.pronouns,
            Field::Pronouns,
            "profile-pronouns",
            "Pronouns",
            hint("Add your pronouns"),
            p,
        ));
    }
    if allowed.avatar {
        let removable = has(&edit.avatar, &edit.saved.avatar);
        list = list.child(picture_buttons(true, removable, p));
    }
    if allowed.banner {
        let removable = has(&edit.banner, &edit.saved.banner);
        list = list.child(picture_buttons(false, removable, p));
    }
    if allowed.accent {
        list = list.child(accent(edit, p));
    }
    if allowed.about {
        list = list.child(
            field(
                &edit.about,
                Field::About,
                "profile-about",
                "About me",
                hint("Tell people about yourself"),
                p,
            )
            .child(
                text(format!("{left} characters left"))
                    .font(SMALL)
                    .color(p.faint),
            ),
        );
    }
    list
}

pub(super) fn view(s: &State, client: &ClientScreen, p: &Palette) -> El {
    let Some(edit) = &client.profile_edit else {
        return col();
    };
    let bot = client.session.kind() == AccountKind::Bot;
    let nitro = client
        .session
        .cache()
        .me()
        .is_some_and(|me| me.premium_type == Some(FULL_NITRO));
    let allowed = Allowed::new(bot, nitro, edit.guild.is_some());
    let missing = match (bot, nitro, edit.guild.is_some()) {
        (false, false, false) => Some("A banner picture needs Nitro."),
        (false, false, true) => Some("A picture, banner and about me for one server need Nitro."),
        (true, _, false) => Some("Bots change their name and description in the developer portal."),
        (..) => None,
    };
    col()
        .w_full()
        .gap(20.0)
        .child(places(client, edit.guild, p))
        .child(
            row()
                .w_full()
                .gap(28.0)
                .items_start()
                .flex_wrap()
                .child(fields(edit, allowed, p))
                .children(preview(client, edit, &s.images, p)),
        )
        .children(missing.map(|missing| note(missing, p)))
}

pub(super) fn actions(client: &ClientScreen, p: &Palette) -> Option<El> {
    let edit = client.profile_edit.as_ref()?;
    if !edit.is_changed() {
        return None;
    }
    let message = match &edit.error {
        Some(error) => text(error.as_str())
            .key("profile-error")
            .color(p.danger_text),
        None => text("You have unsaved changes.").color(p.muted),
    };
    Some(
        row()
            .key("profile-actions")
            .w_full()
            .px(24.0)
            .py(12.0)
            .gap(8.0)
            .center_y()
            .fill(p.card)
            .border_sides([1.0, 0.0, 0.0, 0.0], p.separator)
            .child(message.font(SMALL).wrap().grow(1.0).shrink().min_w(0.0))
            .child(
                button("profile-reset", "Undo changes", Tone::Secondary, p)
                    .on_press(|s: &mut State| s.reset_profile()),
            )
            .child(
                button(
                    "profile-save",
                    if edit.saving {
                        "Saving"
                    } else {
                        "Save changes"
                    },
                    Tone::Primary,
                    p,
                )
                .on_press(|s: &mut State| s.save_profile()),
            ),
    )
}
