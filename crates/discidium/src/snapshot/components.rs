use discidium_core::model::Poll;
use serde_json::Value;

use super::media::media_preview;
use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ComponentItem {
    Text(Rendered),
    Media(Vec<Preview>),
    Buttons(Vec<ButtonItem>),
    Select {
        placeholder: String,
        menu: Value,
    },
    File {
        name: String,
        url: String,
    },
    Divider,
    Section {
        items: Vec<ComponentItem>,
        thumbnail: Option<Preview>,
        button: Option<ButtonItem>,
    },
    Container {
        color: Option<u32>,
        items: Vec<ComponentItem>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ButtonTone {
    Primary,
    Secondary,
    Success,
    Danger,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ButtonTarget {
    Url(String),
    Custom(String),
    None,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ButtonItem {
    pub label: String,
    pub tone: ButtonTone,
    pub target: ButtonTarget,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PollItem {
    pub question: String,
    pub answers: Vec<PollAnswerItem>,
    pub footer: String,
    pub open: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PollAnswerItem {
    pub id: u32,
    pub label: String,
    pub count: u32,
    pub percent: u8,
    pub mine: bool,
}

pub(super) fn poll_item(poll: &Poll, now_ms: u64) -> PollItem {
    let ends = poll.expiry.as_deref().and_then(parse_timestamp_ms);
    let open = !poll.is_finalized() && ends.is_none_or(|ends| ends > now_ms);
    let total: u32 = poll
        .answers
        .iter()
        .map(|answer| poll.votes(answer.answer_id).0)
        .fold(0, u32::saturating_add);
    let answers = poll
        .answers
        .iter()
        .map(|answer| {
            let (count, mine) = poll.votes(answer.answer_id);
            let emoji = answer
                .poll_media
                .emoji
                .as_ref()
                .and_then(|emoji| match (&emoji.name, emoji.id) {
                    (Some(name), None) => Some(format!("{name} ")),
                    (Some(name), Some(_)) => Some(format!(":{name}: ")),
                    (None, _) => None,
                })
                .unwrap_or_default();
            let share = u64::from(count) * 100 / u64::from(total.max(1));
            PollAnswerItem {
                id: answer.answer_id,
                label: emoji + answer.poll_media.text.as_deref().unwrap_or_default(),
                count,
                percent: u8::try_from(share).unwrap_or(100),
                mine,
            }
        })
        .collect();
    let votes = match total {
        1 => "1 vote".to_owned(),
        total => format!("{total} votes"),
    };
    let state = match ends {
        _ if !open => "Poll closed".to_owned(),
        Some(ends) => time_left(ends.saturating_sub(now_ms)),
        None => "No end date".to_owned(),
    };
    let several = if poll.allow_multiselect && open {
        "Pick one or more. "
    } else {
        ""
    };
    PollItem {
        question: poll.question.text.clone().unwrap_or_default(),
        answers,
        footer: format!("{several}{votes}, {}", lowercase_first(&state)),
        open,
    }
}

fn lowercase_first(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_lowercase().chain(letters).collect()
    })
}

fn time_left(left_ms: u64) -> String {
    let minutes = left_ms.div_ceil(60_000);
    let (amount, unit) = match minutes {
        0..60 => (minutes, "minute"),
        60..1440 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    let plural = if amount == 1 { "" } else { "s" };
    format!("{amount} {unit}{plural} left")
}

pub(super) fn component_items(components: &[Value], names: &Names<'_>) -> Vec<ComponentItem> {
    components
        .iter()
        .filter_map(|component| component_item(component, names))
        .collect()
}

fn component_item(component: &Value, names: &Names<'_>) -> Option<ComponentItem> {
    let text = |name: &str| component.get(name).and_then(Value::as_str);
    let children = || {
        component
            .get("components")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
    };
    Some(match component.get("type").and_then(Value::as_u64)? {
        1 => {
            let buttons: Vec<ButtonItem> = children().iter().filter_map(button_item).collect();
            if buttons.is_empty() {
                let select = children().first()?;
                ComponentItem::Select {
                    placeholder: select
                        .get("placeholder")
                        .and_then(Value::as_str)
                        .unwrap_or("Make a selection")
                        .to_owned(),
                    menu: select.clone(),
                }
            } else {
                ComponentItem::Buttons(buttons)
            }
        }
        2 => ComponentItem::Buttons(vec![button_item(component)?]),
        9 => {
            let accessory = component.get("accessory");
            ComponentItem::Section {
                items: component_items(children(), names),
                thumbnail: accessory
                    .and_then(|accessory| accessory.get("media"))
                    .and_then(media_preview),
                button: accessory.and_then(button_item),
            }
        }
        10 => ComponentItem::Text(markdown::render_with(text("content")?, names)),
        12 => ComponentItem::Media(
            component
                .get("items")?
                .as_array()?
                .iter()
                .filter_map(|item| media_preview(item.get("media")?))
                .collect(),
        ),
        13 => ComponentItem::File {
            name: text("name").unwrap_or("file").to_owned(),
            url: component
                .pointer("/file/url")?
                .as_str()
                .filter(|url| url.starts_with("https://"))?
                .to_owned(),
        },
        14 => ComponentItem::Divider,
        17 => ComponentItem::Container {
            color: component
                .get("accent_color")
                .and_then(Value::as_u64)
                .and_then(|color| u32::try_from(color).ok()),
            items: component_items(children(), names),
        },
        _ => return None,
    })
}

pub(super) fn deactivate(items: &mut [ComponentItem]) {
    let disable = |button: &mut ButtonItem| {
        if matches!(button.target, ButtonTarget::Custom(_)) {
            button.target = ButtonTarget::None;
        }
    };
    for item in items {
        match item {
            ComponentItem::Buttons(buttons) => buttons.iter_mut().for_each(disable),
            ComponentItem::Select { menu, .. } => {
                if let Some(menu) = menu.as_object_mut() {
                    menu.insert("disabled".to_owned(), true.into());
                }
            }
            ComponentItem::Section { items, button, .. } => {
                deactivate(items);
                button.iter_mut().for_each(disable);
            }
            ComponentItem::Container { items, .. } => deactivate(items),
            ComponentItem::Text(_)
            | ComponentItem::Media(_)
            | ComponentItem::File { .. }
            | ComponentItem::Divider => {}
        }
    }
}

fn button_item(button: &Value) -> Option<ButtonItem> {
    if button.get("type").and_then(Value::as_u64) != Some(2) {
        return None;
    }
    let text = |pointer: &str| button.pointer(pointer).and_then(Value::as_str);
    let label = match (text("/emoji/name"), text("/label")) {
        (Some(emoji), Some(label)) if text("/emoji/id").is_none() => format!("{emoji} {label}"),
        (_, Some(label)) => label.to_owned(),
        (Some(emoji), None) if text("/emoji/id").is_none() => emoji.to_owned(),
        (Some(emoji), None) => format!(":{emoji}:"),
        (None, None) => "Button".to_owned(),
    };
    let disabled = button.get("disabled").and_then(Value::as_bool) == Some(true);
    let target = match (text("/url"), text("/custom_id")) {
        _ if disabled => ButtonTarget::None,
        (Some(url), _) if url.starts_with("https://") || url.starts_with("http://") => {
            ButtonTarget::Url(url.to_owned())
        }
        (None, Some(id)) => ButtonTarget::Custom(id.to_owned()),
        _ => ButtonTarget::None,
    };
    let tone = match button.get("style").and_then(Value::as_u64) {
        Some(1) => ButtonTone::Primary,
        Some(3) => ButtonTone::Success,
        Some(4) => ButtonTone::Danger,
        _ => ButtonTone::Secondary,
    };
    Some(ButtonItem {
        label,
        tone,
        target,
    })
}

impl ComponentItem {
    fn previews<'a>(&'a self, out: &mut Vec<&'a Preview>) {
        match self {
            Self::Media(previews) => out.extend(previews),
            Self::Section {
                items, thumbnail, ..
            } => {
                out.extend(thumbnail);
                items.iter().for_each(|item| item.previews(out));
            }
            Self::Container { items, .. } => items.iter().for_each(|item| item.previews(out)),
            Self::Text(_)
            | Self::Buttons(_)
            | Self::Select { .. }
            | Self::File { .. }
            | Self::Divider => {}
        }
    }
}

impl MessageItem {
    pub const fn editable(&self) -> bool {
        self.own
            && !self.forwarded
            && self.poll.is_none()
            && self.system.is_none()
            && matches!(self.delivery, Delivery::Sent)
    }

    pub fn image_urls(&self) -> impl Iterator<Item = &str> {
        self.avatar
            .as_deref()
            .into_iter()
            .chain(
                self.reply
                    .iter()
                    .filter_map(|reply| reply.avatar.as_deref()),
            )
            .chain(
                self.reactions
                    .iter()
                    .filter_map(|reaction| reaction.image.as_deref()),
            )
            .chain(
                self.reactions
                    .iter()
                    .flat_map(|reaction| &reaction.reactors)
                    .filter_map(|person| person.avatar.as_deref()),
            )
            .chain(self.stickers.iter().map(|(_, url)| url.as_str()))
            .chain(
                self.attachments
                    .iter()
                    .filter_map(|attachment| Some(attachment.preview.as_ref()?.url.as_str())),
            )
            .chain(
                self.embeds
                    .iter()
                    .flat_map(|embed| embed.image.iter().chain(&embed.thumbnail))
                    .map(|preview| preview.url.as_str()),
            )
            .chain(
                self.component_previews()
                    .map(|preview| preview.url.as_str()),
            )
    }

    pub fn component_previews(&self) -> impl Iterator<Item = &Preview> {
        let mut previews = Vec::new();
        for item in &self.components {
            item.previews(&mut previews);
        }
        previews.into_iter()
    }
}

#[cfg(test)]
mod tests;
