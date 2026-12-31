use std::f32::consts::PI;

use rune::{Color, Cursor, El, Icon, Tx, el, icon, row};

use super::controls::icon_button;
use crate::icons;
use crate::palette::Palette;
use crate::state::State;
use crate::state::stage::{Device, DeviceMenu, Spotted};

const ARROW: f32 = 20.0;
const DOT: f32 = 9.0;

pub(super) const fn menu_anchor(menu: DeviceMenu) -> &'static str {
    match (menu.from, menu.device) {
        (Spotted::Panel, Device::Microphone) => "toggle-microphone",
        (Spotted::Panel, Device::Speakers) => "toggle-headphones",
        (Spotted::Stage, Device::Microphone) => "stage-choose-microphone",
        (Spotted::Stage, Device::Speakers) => "stage-choose-speakers",
    }
}

fn half(key: &str, label: &str, glyph: &'static Icon, off: bool, p: &Palette) -> El {
    el().key(key.to_owned())
        .center()
        .hover(p.hover)
        .press(p.selected)
        .hover_group()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label.to_owned())
        .help(label.to_owned())
        .focusable(true)
        .child(
            icon(glyph, 20.0)
                .color(if off { p.danger_text } else { p.muted })
                .group_color(if off { p.danger_text } else { p.heading }),
        )
}

fn control(menu: DeviceMenu, toggle: El, off: bool, size: f32, p: &Palette) -> El {
    match menu.from {
        Spotted::Panel => {
            let toggle = toggle
                .size(size, size)
                .radius(8.0)
                .role("switch")
                .checked(!off)
                .on_secondary_press(move |s: &mut State, _, _: &mut Tx| s.choose_device(menu));
            if off {
                toggle
                    .fill(p.danger.alpha(0.22))
                    .hover(p.danger.alpha(0.32))
            } else {
                toggle
            }
        }
        Spotted::Stage => split(menu, toggle, off, size, p),
    }
}

fn hint(menu: DeviceMenu, label: &str) -> String {
    match (menu.from, menu.device) {
        (Spotted::Panel, Device::Microphone) => {
            format!("{label}. Right-click to choose a microphone.")
        }
        (Spotted::Panel, Device::Speakers) => format!("{label}. Right-click to choose speakers."),
        (Spotted::Stage, _) => label.to_owned(),
    }
}

fn split(menu: DeviceMenu, toggle: El, off: bool, size: f32, p: &Palette) -> El {
    let label = match menu.device {
        Device::Microphone => "Choose a microphone",
        Device::Speakers => "Choose speakers",
    };
    let line = if off {
        p.danger_text.alpha(0.2)
    } else {
        Color::TRANSPARENT
    };
    let arrow = el()
        .key(menu_anchor(menu))
        .size(ARROW, size)
        .center()
        .corners([0.0, 8.0, 8.0, 0.0])
        .hover(p.hover)
        .press(p.selected)
        .hover_group()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .on_press(move |s: &mut State| s.choose_device(menu))
        .child(
            icon(&icons::CHEVRON_DOWN, 14.0)
                .color(if off { p.danger_text } else { p.muted })
                .group_color(if off { p.danger_text } else { p.heading }),
        );
    row()
        .h(size)
        .radius(8.0)
        .fill(if off {
            p.danger.alpha(0.22)
        } else {
            Color::TRANSPARENT
        })
        .child(
            toggle
                .size(size, size)
                .corners([8.0, 0.0, 0.0, 8.0])
                .role("switch")
                .checked(!off),
        )
        .child(el().size(1.0, size).fill(line))
        .child(arrow)
}

pub(super) fn microphone(s: &State, from: Spotted, size: f32, p: &Palette) -> El {
    let voice = &s.settings.voice;
    let off = voice.muted || voice.deafened;
    let (label, glyph) = if off {
        ("Unmute", &icons::MUTED)
    } else {
        ("Mute", &icons::MICROPHONE)
    };
    let key = match from {
        Spotted::Panel => "toggle-microphone",
        Spotted::Stage => "stage-microphone",
    };
    let menu = DeviceMenu {
        device: Device::Microphone,
        from,
    };
    let toggle = half(key, label, glyph, off, p)
        .help(hint(menu, label))
        .on_press(|s: &mut State| s.toggle_microphone());
    control(menu, toggle, off, size, p)
}

pub(super) fn headphones(s: &State, from: Spotted, size: f32, p: &Palette) -> El {
    let off = s.settings.voice.deafened;
    let (label, glyph) = if off {
        ("Undeafen", &icons::DEAFENED)
    } else {
        ("Deafen", &icons::HEADPHONES)
    };
    let key = match from {
        Spotted::Panel => "toggle-headphones",
        Spotted::Stage => "stage-headphones",
    };
    let menu = DeviceMenu {
        device: Device::Speakers,
        from,
    };
    let toggle = half(key, label, glyph, off, p)
        .help(hint(menu, label))
        .on_press(|s: &mut State| s.toggle_deafen());
    control(menu, toggle, off, size, p)
}

pub(super) fn hung_up(size: f32, color: Color) -> El {
    icon(&icons::PHONE, size).color(color).rotate(PI * 0.75)
}

pub(super) fn chat_button(shown: bool, unread: bool, mentions: u32, p: &Palette) -> El {
    let label = match (shown, mentions, unread) {
        (true, ..) => "Hide chat".to_owned(),
        (false, 1, _) => "Show chat, 1 mention".to_owned(),
        (false, 2.., _) => format!("Show chat, {mentions} mentions"),
        (false, 0, true) => "Show chat, unread messages".to_owned(),
        (false, 0, false) => "Show chat".to_owned(),
    };
    let button = icon_button("toggle-chat", &label, &icons::CHAT, 36.0, p)
        .expanded(shown)
        .on_press(|s: &mut State, _tx: &mut Tx| s.toggle_chat());
    if shown {
        button
    } else if mentions > 0 {
        button.child(super::badge(mentions, p).pin(None, Some(0.0), Some(0.0), None))
    } else {
        button.children(unread.then(|| {
            el().key("chat-unread")
                .size(DOT, DOT)
                .radius(DOT / 2.0)
                .fill(p.heading)
                .pin(None, Some(4.0), Some(4.0), None)
        }))
    }
}
