use rune::{Color, Cursor, El, ScrollSpec, col, el, icon, row, text};

use crate::icons;
use crate::palette::{Palette, SMALL_STRONG};
use crate::state::State;
use crate::state::broadcast::{AudioMode, Chooser, Outputs};
use crate::stream_audio::App;
use crate::view::controls::{note, radio, section, spinner, with_scroll_bar};

pub(super) fn controls(chooser: &Chooser, p: &Palette, short: bool) -> El {
    if chooser.window_audio.is_some() {
        return note("Looking for the window's audio…", p);
    }
    let outputs = &chooser.outputs;
    let panel = col()
        .w_full()
        .gap(8.0)
        .child(section("Stream audio", p))
        .child(modes(outputs, p));
    match outputs.mode {
        AudioMode::Off => panel,
        AudioMode::Device => panel
            .child(note(
                "Viewers hear everything on this output, including Discidium.",
                p,
            ))
            .child(choices(outputs, p, short)),
        AudioMode::Include | AudioMode::Exclude => panel.child(choices(outputs, p, short)),
    }
}

fn modes(outputs: &Outputs, p: &Palette) -> El {
    let modes = [
        (AudioMode::Off, "off", "Off", "Share no audio"),
        (
            AudioMode::Include,
            "include",
            "Apps",
            "Share only the apps you unmute",
        ),
        (
            AudioMode::Exclude,
            "exclude",
            "Desktop",
            "Share current and new apps unless you mute them",
        ),
        (
            AudioMode::Device,
            "device",
            "Device",
            "Share everything playing on one output device, including call audio",
        ),
    ];
    let buttons = modes
        .into_iter()
        .filter(|(mode, ..)| !cfg!(target_os = "macos") || *mode != AudioMode::Device)
        .map(|(mode, key, label, hint)| {
            let active = mode == outputs.mode;
            el().key(format!("share-mode-{key}"))
                .h(32.0)
                .grow(1.0)
                .center()
                .radius(6.0)
                .role("radio")
                .label(label)
                .help(hint)
                .checked(active)
                .focusable(true)
                .cursor(Cursor::Pointer)
                .fill(if active { p.accent } else { Color::TRANSPARENT })
                .hover(if active { p.accent } else { p.hover })
                .child(text(label).font(SMALL_STRONG).color(if active {
                    Color::WHITE
                } else {
                    p.text
                }))
                .on_press(move |s: &mut State| {
                    s.edit_stream_audio(|outputs| outputs.select_mode(mode))
                })
        });
    row()
        .w_full()
        .padding(3.0)
        .radius(8.0)
        .fill(p.sidebar)
        .key("share-audio")
        .role("radiogroup")
        .label("Audio source")
        .children(buttons)
}

fn sound_row(key: impl Into<String>, name: &str, audible: bool, p: &Palette) -> El {
    let (speaker, color) = if audible {
        (&icons::VOICE, p.online_text)
    } else {
        (&icons::VOLUME_OFF, p.danger_text)
    };
    row()
        .key(key.into())
        .w_full()
        .h(36.0)
        .center_y()
        .gap(10.0)
        .px(10.0)
        .radius(6.0)
        .hover(p.hover)
        .role("switch")
        .checked(audible)
        .label(name.to_owned())
        .cursor(Cursor::Pointer)
        .focusable(true)
        .child(
            text(name.to_owned())
                .font(SMALL_STRONG)
                .color(p.heading)
                .truncate_middle()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .children((!audible).then(|| text("Muted").font(crate::palette::TIME).color(color)))
        .child(icon(speaker, 18.0).color(color))
}

fn app_row(app: &App, outputs: &Outputs, p: &Palette) -> El {
    let selected = outputs.selected.iter().any(|other| app.pid == other.pid);
    let audible = selected == (outputs.mode == AudioMode::Include);
    let app = app.clone();
    let label = format!("{} ({})", app.name, app.pid);
    let duplicate = outputs
        .apps
        .iter()
        .any(|other| other.pid != app.pid && other.name == app.name);
    let name = if duplicate { &label } else { &app.name };
    let action = if audible { "Mute" } else { "Unmute" };
    sound_row(format!("share-app-{}", app.pid), name, audible, p)
        .help(format!("{action} {label} for viewers"))
        .on_press(move |s: &mut State| {
            s.edit_stream_audio(|outputs| {
                if selected {
                    outputs.selected.retain(|other| other.pid != app.pid);
                } else {
                    outputs.selected.push(app.clone());
                }
            })
        })
}

fn app_list(mut list: El, outputs: &Outputs, p: &Palette) -> El {
    let media = sound_row("share-app-self", "Discidium", outputs.media, p)
        .help("Share audio files and voice messages you play, without call audio or notifications.")
        .on_press(|s: &mut State| s.edit_stream_audio(|outputs| outputs.media = !outputs.media));
    if let Some(error) = &outputs.error {
        return list.child(note(error, p)).child(media);
    }
    if !outputs.loading() && outputs.apps.is_empty() {
        list = list.child(note("No apps are playing audio.", p));
    }
    let index = outputs.apps.partition_point(|app| {
        app.name
            .chars()
            .flat_map(char::to_lowercase)
            .lt("discidium".chars())
    });
    let (before, after) = outputs.apps.split_at(index);
    let row = |app: &App| app_row(app, outputs, p);
    list.children(before.iter().map(row))
        .child(media)
        .children(after.iter().map(row))
}

fn choices(outputs: &Outputs, p: &Palette, short: bool) -> El {
    let height = if short { 176.0 } else { 214.0 };
    let mut list = col()
        .key("share-audio-list")
        .w_full()
        .gap(2.0)
        .scroll(ScrollSpec::default());

    if outputs.mode == AudioMode::Device {
        list = list
            .max_h(height)
            .child(
                radio(
                    "share-output-default",
                    "System default",
                    outputs.device.is_none(),
                    p,
                )
                .on_press(|s: &mut State| s.edit_stream_audio(|outputs| outputs.device = None)),
            )
            .children(outputs.devices.iter().enumerate().map(|(i, device)| {
                let chosen = outputs
                    .device
                    .as_ref()
                    .is_some_and(|current| current.id == device.id);
                let device = device.clone();
                radio(format!("share-output-{i}"), device.name(), chosen, p)
                    .help(device.name().to_owned())
                    .on_press(move |s: &mut State| {
                        s.edit_stream_audio(|outputs| outputs.device = Some(device.clone()))
                    })
            }));
    } else {
        list = app_list(list.max_h(height + 44.0), outputs, p);
    }
    with_scroll_bar(
        list.children(outputs.loading().then(|| spinner(18.0, p))),
        p,
    )
}
