use discidium_audio::DeviceInfo;
use rune::{Align, El, Side, col, row, text};

use super::controls::{menu, menu_divider, menu_item, section, slider};
use crate::icons;
use crate::palette::Palette;
use crate::settings::VoiceSettings;
use crate::state::State;
use crate::state::stage::{Device, DeviceMenu};

const LIST: f32 = 260.0;

type Pick = fn(&mut VoiceSettings) -> &mut Option<String>;

struct Kind<'a> {
    title: &'static str,
    prefix: &'static str,
    volume: &'static str,
    list: &'a [DeviceInfo],
    pick: Pick,
    chosen: Option<&'a String>,
    loudness: u16,
    set: fn(&mut VoiceSettings, u16),
}

fn kind(s: &State, device: Device) -> Kind<'_> {
    let voice = &s.settings.voice;
    let known = &s.voice.devices;
    match device {
        Device::Microphone => Kind {
            title: "Microphone",
            prefix: "use-microphone",
            volume: "Microphone volume",
            list: &known.inputs,
            pick: |voice| &mut voice.input,
            chosen: voice.input.as_ref(),
            loudness: voice.input_volume,
            set: |voice, value| voice.input_volume = value,
        },
        Device::Speakers => Kind {
            title: "Speakers",
            prefix: "use-speakers",
            volume: "Speaker volume",
            list: &known.outputs,
            pick: |voice| &mut voice.output,
            chosen: voice.output.as_ref(),
            loudness: voice.output_volume,
            set: |voice, value| voice.output_volume = value,
        },
    }
}

fn choice(key: String, name: &str, id: Option<String>, on: bool, pick: Pick, p: &Palette) -> El {
    menu_item(key, name, on.then_some(&icons::CHECK), false, p)
        .role("menuitemradio")
        .checked(on)
        .on_press(move |s: &mut State| {
            let id = id.clone();
            s.close_devices();
            s.change_settings(|settings| *pick(&mut settings.voice) = id);
        })
}

fn view(s: &State, open: DeviceMenu, p: &Palette) -> El {
    let kind = kind(s, open.device);
    let pick = kind.pick;
    let set = kind.set;
    let chosen = kind
        .chosen
        .filter(|id| kind.list.iter().any(|device| device.id == **id));
    let usual = choice(
        format!("{}-default", kind.prefix),
        "Same as the system",
        None,
        chosen.is_none(),
        pick,
        p,
    );
    menu("device-menu", p)
        .w(296.0)
        .label(kind.title)
        .modal(true, |s: &mut State| s.close_devices())
        .child(section(kind.title, p).px(10.0).py(4.0))
        .child(
            col()
                .key("device-list")
                .w_full()
                .max_h(LIST)
                .gap(2.0)
                .scroll(rune::ScrollSpec::default())
                .child(usual)
                .children(kind.list.iter().map(|device| {
                    choice(
                        format!("{}-device-{}", kind.prefix, device.id),
                        &device.name,
                        Some(device.id.clone()),
                        chosen == Some(&device.id),
                        pick,
                        p,
                    )
                })),
        )
        .child(menu_divider(p))
        .child(
            col()
                .w_full()
                .px(10.0)
                .py(4.0)
                .gap(2.0)
                .child(
                    text(kind.volume)
                        .font(crate::palette::SMALL_STRONG)
                        .color(p.text),
                )
                .child(row().child(slider(
                    "device-volume".to_owned(),
                    kind.volume,
                    kind.loudness,
                    200,
                    p,
                    move |s: &mut State, value| {
                        s.change_settings(|settings| set(&mut settings.voice, value));
                    },
                ))),
        )
        .child(menu_divider(p))
        .child(
            menu_item(
                "device-settings",
                "Voice settings",
                Some(&icons::SETTINGS),
                false,
                p,
            )
            .on_press(|s: &mut State| s.open_voice_settings()),
        )
        .anchored_fit(
            super::call::menu_anchor(open),
            Side::Top,
            Align::Center,
            8.0,
        )
}

pub(super) fn open(s: &State, p: &Palette) -> Option<El> {
    let shown = s.client().is_some_and(|client| !client.is_locked());
    s.call_screen
        .devices
        .filter(|_| shown)
        .map(|open| view(s, open, p))
}
