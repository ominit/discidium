use discidium_audio::DeviceInfo;
use rune::{El, col, el, row, text};

use super::super::controls::{Tone, button, divider, note, radio, section, slider, strong};
use super::{Toggle, toggle};
use crate::palette::{Palette, SMALL};
use crate::settings::VoiceSettings;
use crate::state::State;

const QUIET: f32 = -80.0;
const METER: f32 = 252.0;

const PROCESSING: [Toggle; 5] = [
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
    Toggle {
        key: "double-click-to-join",
        title: "Double-click to join voice channels",
        detail: "One click only opens the channel, so you can see who's there first.",
        field: |s| &mut s.voice.double_click_to_join,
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
    radio(key, name, chosen, p).on_press(move |s: &mut State| {
        let id = id.clone();
        s.change_settings(|settings| *pick(&mut settings.voice) = id);
    })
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
                format!("{kind}-device-{}", info.id),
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
    let sharing = s.broadcast.sharing_audio();
    let level = s.voice.level.unwrap_or(QUIET);
    let filled = ((level - QUIET) / -QUIET).clamp(0.0, 1.0) * METER;
    let advice = match (&s.voice.problem, testing, s.voice.level) {
        (Some(problem), true, _) => problem.as_str(),
        (_, true, None) => "Waiting for your microphone.",
        (_, true, Some(_)) => {
            "Talk normally. The bar is green when others would hear you. Use headphones, or you'll hear an echo."
        }
        (_, false, _) if sharing => {
            "Stop sharing system audio before testing. Viewers could hear your microphone."
        }
        (_, false, _) => "Plays your voice back to you without sending it to the call.",
    };
    let in_call = testing && s.call().is_some();
    row()
        .w_full()
        .py(16.0)
        .gap(16.0)
        .items_start()
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(8.0)
                .child(strong("Test your microphone", p))
                .child(note(advice, p).key("microphone-test-advice"))
                .children(in_call.then(|| {
                    note(
                        "You're muted and deafened in your call until the test stops.",
                        p,
                    )
                    .key("microphone-test-silence")
                }))
                .children(testing.then(|| {
                    el().key("microphone-level")
                        .size(METER, 6.0)
                        .radius(3.0)
                        .fill(p.selected)
                        .child(
                            el().size(filled, 6.0)
                                .radius(3.0)
                                .fill(if s.voice.would_send { p.online } else { p.idle })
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
            .disabled(sharing && !testing)
            .opacity(if sharing && !testing { 0.5 } else { 1.0 })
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

fn input_mode(s: &State, p: &Palette) -> El {
    let mut block = col().w_full().child(toggle(
        s,
        &Toggle {
            key: "push-to-talk",
            title: "Push to talk",
            detail: "Hold a shortcut to speak, even when you're in another app.",
            field: |settings| &mut settings.voice.push_to_talk,
        },
        p,
    ));
    if !s.settings.voice.push_to_talk {
        return block.child(divider(p)).child(sensitivity(s, p));
    }

    let label = if s.talk.recording {
        "Press a shortcut…".to_owned()
    } else {
        s.talk_key_label()
    };
    let caption = if s.talk.recording {
        "Press a function key or a key combination. Escape cancels."
    } else if s.talk.pending {
        "Waiting for your desktop to register the shortcut…"
    } else {
        "Click the shortcut to change it. During calls, other apps can't use this shortcut."
    };
    block = block.child(
        row()
            .w_full()
            .center_y()
            .gap(12.0)
            .pb(16.0)
            .child(note(caption, p).grow(1.0).shrink().min_w(0.0))
            .child(
                button(
                    "talk-key",
                    &label,
                    if s.talk.recording {
                        Tone::Primary
                    } else {
                        Tone::Secondary
                    },
                    p,
                )
                .on_press(State::record_talk_key)
                .on_key_preview(State::capture_talk_key)
                .on_focus_change(|s: &mut State, focused, _tx: &mut rune::Tx| {
                    if !focused {
                        s.talk.recording = false;
                    }
                }),
            ),
    );
    if let Some(problem) = &s.talk.problem {
        block = block.child(
            text(problem.as_str())
                .key("talk-error")
                .role("alert")
                .font(SMALL)
                .color(p.danger_text)
                .wrap()
                .pb(12.0),
        );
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
        .child(input_mode(s, p));
    for item in &PROCESSING {
        page = page.child(divider(p)).child(toggle(s, item, p));
    }
    page
}
