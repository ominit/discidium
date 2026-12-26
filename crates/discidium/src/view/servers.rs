mod channel;
mod check;
mod invite;
mod member;
mod pages;
mod post;
mod server;

use discidium_core::model::{GuildId, User, UserId};
use discidium_core::{Cache, model::ChannelId};
use rune::{
    Color, Cursor, El, ScrollSpec, TextEdit, auto_grow, col, el, icon, row, text, text_input,
};

use super::controls::{Face, Tone, button, dialog, face, note, section, spinner};
use crate::format::initials;
use crate::icons;
use crate::images::Images;
use crate::palette::{BODY, BODY_STRONG, Palette, SMALL, SMALL_STRONG, TITLE};
use crate::state::servers::{Dialog, Field};
use crate::state::{ClientScreen, State};

pub(super) use member::menu as member_menu;
pub(super) use pages::first_tab;

fn input(
    edit: &TextEdit,
    key: &str,
    label: &str,
    placeholder: &str,
    field: Field,
    p: &Palette,
) -> El {
    text_input(edit, BODY)
        .single_line()
        .key(key.to_owned())
        .label(label.to_owned())
        .placeholder(placeholder.to_owned(), p.faint)
        .color(p.text)
        .w_full()
        .padding(10.0)
        .radius(8.0)
        .fill(p.input)
        .border(1.0, p.outline)
        .on_edit(move |s: &mut State| s.manage_field(field))
}

struct Area<'a> {
    edit: &'a TextEdit,
    key: &'a str,
    label: &'a str,
    placeholder: &'a str,
    field: Field,
    rows: (usize, usize),
}

fn area(area: &Area<'_>, p: &Palette) -> El {
    let field = area.field;
    let edit = text_input(area.edit, BODY)
        .key(area.key.to_owned())
        .label(area.label.to_owned())
        .placeholder(area.placeholder.to_owned(), p.faint)
        .color(p.text)
        .w_full()
        .on_edit(move |s: &mut State| s.manage_field(field));
    let (least, most) = area.rows;
    col()
        .w_full()
        .padding(10.0)
        .radius(8.0)
        .fill(p.input)
        .border(1.0, p.outline)
        .child(auto_grow(edit, least, most))
}

fn labeled(title: &str, body: El, p: &Palette) -> El {
    col().w_full().gap(6.0).child(section(title, p)).child(body)
}

fn choice(key: String, label: &str, chosen: bool, p: &Palette) -> El {
    row()
        .key(key)
        .h(30.0)
        .px(12.0)
        .center()
        .radius(8.0)
        .fill(if chosen { p.accent } else { p.selected })
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("radio")
        .label(label.to_owned())
        .checked(chosen)
        .focusable(true)
        .child(text(label.to_owned()).font(SMALL_STRONG).color(if chosen {
            Color::WHITE
        } else {
            p.text
        }))
}

fn choices<T: Copy + PartialEq + 'static>(
    key: &str,
    options: &[(T, &str)],
    current: T,
    p: &Palette,
    pick: impl Fn(&mut State, T) + Copy + 'static,
) -> El {
    row()
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .role("radiogroup")
        .children(options.iter().enumerate().map(|(index, (value, label))| {
            let value = *value;
            choice(format!("{key}-{index}"), label, value == current, p)
                .on_press(move |s: &mut State| pick(s, value))
        }))
}

fn checkbox(checked: bool, p: &Palette) -> El {
    el().size(20.0, 20.0)
        .radius(5.0)
        .center()
        .fill(if checked {
            p.accent
        } else {
            Color::TRANSPARENT
        })
        .border(1.0, if checked { p.accent } else { p.faint })
        .children(checked.then(|| icon(&icons::CHECK, 14.0).color(Color::WHITE)))
}

fn problem(client: &ClientScreen, p: &Palette) -> Option<El> {
    if client.manage.captcha.is_some() {
        return Some(captcha(p));
    }
    client.manage.error.as_ref().map(|error| {
        text(error.as_str())
            .key("manage-error")
            .font(SMALL)
            .color(p.danger_text)
            .wrap()
    })
}

pub(super) fn captcha(p: &Palette) -> El {
    row()
        .key("manage-captcha")
        .w_full()
        .gap(12.0)
        .center_y()
        .child(
            note(
                "Discord wants to check you're human. Finish the CAPTCHA in your browser.",
                p,
            )
            .grow(1.0)
            .shrink(),
        )
        .child(
            button("captcha-again", "Open it again", Tone::Secondary, p)
                .on_press(|s: &mut State| s.reopen_server_captcha()),
        )
}

fn heading(title: &str, p: &Palette) -> El {
    text(title.to_owned())
        .font(TITLE)
        .color(p.heading)
        .wrap_anywhere()
}

fn card() -> El {
    col().w(440.0).padding(20.0).gap(14.0)
}

fn footer(
    client: &ClientScreen,
    action: &str,
    tone: Tone,
    p: &Palette,
    submit: impl Fn(&mut State) + 'static,
) -> El {
    let busy = client.manage.busy.is_some();
    row()
        .key("manage-footer")
        .w_full()
        .pt(4.0)
        .gap(8.0)
        .center_y()
        .justify_end()
        .children(busy.then(|| spinner(18.0, p)))
        .child(
            button("manage-cancel", "Cancel", Tone::Secondary, p)
                .on_press(|s: &mut State| s.close_dialog()),
        )
        .child(
            button("manage-submit", action, tone, p)
                .preserve_focus_on_press(true)
                .opacity(if busy { 0.5 } else { 1.0 })
                .on_press(submit),
        )
}

fn framed(title: &str, body: El, p: &Palette) -> El {
    dialog(
        "manage-dialog",
        title,
        p,
        |s: &mut State| s.close_dialog(),
        body.shrink().min_h(0.0).scroll(ScrollSpec::default()),
    )
}

fn name_in(cache: &Cache, guild: GuildId, user: UserId) -> String {
    cache
        .nickname(guild, user)
        .or_else(|| cache.user(user).map(User::display_name))
        .unwrap_or("this person")
        .to_owned()
}

fn channel_name(cache: &Cache, channel: ChannelId) -> String {
    cache.channel(channel).map_or_else(
        || "a channel you can't see".to_owned(),
        |channel| format!("#{}", cache.channel_label(channel)),
    )
}

fn person(user: &User, name: &str, detail: &str, images: &Images, p: &Palette) -> El {
    let avatar = user.avatar_url(96);
    let wanted = avatar.clone();
    row()
        .w_full()
        .min_h(44.0)
        .px(8.0)
        .py(6.0)
        .gap(12.0)
        .center_y()
        .radius(8.0)
        .on_visible(move |s: &mut State, visible, _tx| {
            if let Some(url) = wanted.as_ref().filter(|_| visible) {
                s.images.request(url, crate::images::AVATAR_PT);
            }
        })
        .child(face(
            &Face {
                initials: &initials(name),
                seed: user.id.get(),
                image: avatar.as_deref().and_then(|url| images.get(url)),
                status: None,
            },
            32.0,
            p.card,
            p,
        ))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(name.to_owned())
                        .font(BODY_STRONG)
                        .color(p.heading)
                        .truncate(),
                )
                .child(
                    text(detail.to_owned())
                        .font(SMALL)
                        .color(p.muted)
                        .wrap_anywhere(),
                ),
        )
}

pub(super) fn view(s: &State, client: &ClientScreen, p: &Palette) -> Vec<El> {
    let dialog = client.manage.dialog.as_ref().map(|open| match open {
        Dialog::Invite(open) => invite::view(open, client, &s.images, p),
        Dialog::Member(open) => member::view(open, client, p),
        Dialog::NewChannel(open) => channel::create(open, client, p),
        Dialog::NewServer(open) => server::create(open, client, &s.images, p),
        Dialog::DeleteServer(open) => server::delete(open, client, p),
        Dialog::Post(open) => post::view(open, s, client, p),
    });
    client
        .manage
        .page
        .and_then(|page| pages::view(s, client, page, p))
        .into_iter()
        .chain(dialog)
        .chain(
            client
                .manage
                .check
                .as_ref()
                .map(|check| check::view(check, p)),
        )
        .collect()
}
