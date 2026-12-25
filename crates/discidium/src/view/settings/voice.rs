use discidium_audio::DeviceInfo;
use rune::{Cursor, El, col, el, row, text};

use super::super::controls::{Tone, button, divider, note, section, slider, strong};
use super::{Toggle, toggle};
use crate::palette::{BODY, Palette, SMALL};
use crate::settings::VoiceSettings;
use crate::state::State;

const QUIET: f32 = -80.0;
const METER: f32 = 252.0;

const PROCESSING: [Toggle; 4] = [
    Toggle {
        key: "echo-cancellation",
        title: "Echo cancellation",
        detail: "Removes what your speakers play from your microphone, so people don't hear themselves.",
        field: |s| &mut s.voice.echo_cancellation,
    },
    Toggle {
        key: "noise-suppression",
        title: "Noise suppression",
        detail: "Turns down steady background noise such as fans.",
        field: |s| &mut s.voice.noise_suppression,
    },
    Toggle {
        key: "automatic-gain",
        title: "Even out your volume",
        detail: "Turns your microphone up when you're quiet and down when you're loud.",
        field: |s| &mut s.voice.automatic_gain,
    },
    Toggle {
        key: "call-sounds",
        title: "Call sounds",
        detail: "Rings when someone calls you, and plays a short sound when someone joins or leaves and when you mute.",
        field: |s| &mut s.voice.sounds,
    },
];

type Pick = fn(&mut VoiceSettings) -> &mut Option<String>;

fn device(
    key: String,
    name: &str,
    id: Option<String>,
    chosen: bool,
    pick: Pick,
    p: &Palette,
) -> El {
    row()
        .key(key)
        .w_full()
        .h(36.0)
        .px(10.0)
        .gap(10.0)
        .center_y()
        .radius(8.0)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("radio")
        .label(name.to_owned())
        .checked(chosen)
        .focusable(true)
        .on_press(move |s: &mut State| {
            let id = id.clone();
            s.change_settings(|settings| *pick(&mut settings.voice) = id);
        })
        .child(
            el().size(16.0, 16.0)
                .radius(8.0)
                .center()
                .border(1.5, if chosen { p.accent } else { p.faint })
                .children(chosen.then(|| el().size(8.0, 8.0).radius(4.0).fill(p.accent))),
        )
        .child(
            text(name.to_owned())
                .font(BODY)
                .color(if chosen { p.heading } else { p.text })
                .truncate()
                .shrink()
                .min_w(0.0),
        )
}

fn devices(
    kind: &str,
    list: &[DeviceInfo],
    chosen: Option<&String>,
    pick: Pick,
    p: &Palette,
) -> El {
    let known = chosen.is_some_and(|id| list.iter().any(|device| device.id == *id));
    col()
        .w_full()
        .role("radiogroup")
        .child(device(
            format!("{kind}-default"),
            "Same as the system",
            None,
            !known,
            pick,
            p,
        ))
        .children(list.iter().map(|info| {
            device(
                format!("{kind}-{}", info.id),
                &info.name,
                Some(info.id.clone()),
                known && chosen == Some(&info.id),
                pick,
                p,
            )
        }))
}

fn volume(key: &str, label: &str, value: u16, set: fn(&mut VoiceSettings, u16), p: &Palette) -> El {
    row()
        .w_full()
        .py(8.0)
        .px(10.0)
        .gap(16.0)
        .center_y()
        .child(strong(label, p).grow(1.0))
        .child(slider(
            key.to_owned(),
            label,
            value,
            200,
            p,
            move |s: &mut State, value| {
                s.change_settings(|settings| set(&mut settings.voice, value));
            },
        ))
}

fn meter(s: &State, p: &Palette) -> El {
    let testing = s.voice.testing;
    let level = s.voice.level.unwrap_or(QUIET);
    let filled = ((level - QUIET) / -QUIET).clamp(0.0, 1.0) * METER;
    let advice = match (&s.voice.problem, testing, s.voice.level) {
        (Some(problem), true, _) => problem.clone(),
        (_, true, None) => "Waiting for your microphone.".to_owned(),
        (_, true, Some(_)) => "Talk normally. The bar should move well past halfway.".to_owned(),
        (_, false, _) => "Shows how loud you are. Nobody can hear the test.".to_owned(),
    };
    row()
        .w_full()
        .py(16.0)
        .gap(16.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(8.0)
                .child(strong("Test your microphone", p))
                .child(note(&advice, p))
                .children(testing.then(|| {
                    el().key("microphone-level")
                        .size(METER, 6.0)
                        .radius(3.0)
                        .fill(p.selected)
                        .child(
                            el().size(filled, 6.0)
                                .radius(3.0)
                                .fill(p.online)
                                .absolute(0.0, 0.0),
                        )
                })),
        )
        .child(
            button(
                "microphone-test",
                if testing { "Stop test" } else { "Start test" },
                Tone::Secondary,
                p,
            )
            .on_press(|s: &mut State| s.test_microphone()),
        )
}

fn sensitivity(s: &State, p: &Palette) -> El {
    let manual = s.settings.voice.sensitivity;
    let mut block = col().w_full().py(16.0).gap(10.0).child(
        row()
            .w_full()
            .gap(16.0)
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(strong("Detect speech automatically", p))
                    .child(
                        text("Sends sound only while you talk. Turn this off to set how loud you have to be.")
                            .font(SMALL)
                            .color(p.muted)
                            .wrap(),
                    ),
            )
            .child(super::switch(
                "automatic-sensitivity",
                "Detect speech automatically",
                manual.is_none(),
                p,
                |s: &mut State| {
                    s.change_settings(|settings| {
                        let voice = &mut settings.voice;
                        voice.sensitivity = match voice.sensitivity {
                            Some(_) => None,
                            None => Some(-50),
                        };
                    });
                },
            )),
    );
    if let Some(threshold) = manual {
        let percent = u16::from(threshold.unsigned_abs().min(100));
        block = block.child(slider(
            "sensitivity".to_owned(),
            "Sensitivity",
            percent,
            100,
            p,
            |s: &mut State, percent| {
                s.change_settings(|settings| {
                    settings.voice.sensitivity =
                        Some(-i8::try_from(percent.min(100)).unwrap_or(100));
                });
            },
        ));
    }
    block
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    let voice = &s.settings.voice;
    let list = &s.voice.devices;
    let mut page = col()
        .w_full()
        .child(section("Microphone", p).pt(12.0).pb(4.0))
        .child(devices(
            "input",
            &list.inputs,
            voice.input.as_ref(),
            |voice| &mut voice.input,
            p,
        ))
        .child(volume(
            "input-volume",
            "Microphone volume",
            voice.input_volume,
            |voice, value| voice.input_volume = value,
            p,
        ))
        .child(section("Speakers", p).pt(16.0).pb(4.0))
        .child(devices(
            "output",
            &list.outputs,
            voice.output.as_ref(),
            |voice| &mut voice.output,
            p,
        ))
        .child(volume(
            "output-volume",
            "Speaker volume",
            voice.output_volume,
            |voice, value| voice.output_volume = value,
            p,
        ))
        .child(el().h(8.0))
        .child(divider(p))
        .child(meter(s, p))
        .child(divider(p))
        .child(sensitivity(s, p));
    for item in &PROCESSING {
        page = page.child(divider(p)).child(toggle(s, item, p));
    }
    page
}
