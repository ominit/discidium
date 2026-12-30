use std::borrow::Cow;

use discidium_core::model::Poll;
use serde_json::Value;

use super::media::{lightbox, media_preview};
use super::*;
use crate::images::{AVATAR_PT, EMOJI_PT};

const STICKER_PT: f32 = 160.0;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ComponentItem {
    Text(Rendered),
    Media(Vec<(Preview, Option<Lightbox>)>),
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
    pub votes: String,
    pub time: String,
    pub open: bool,
    pub several: bool,
}

impl PollItem {
    pub fn voted(&self) -> bool {
        self.answers.iter().any(|answer| answer.mine)
    }

    pub fn is_winner(&self, answer: &PollAnswerItem) -> bool {
        let most = self.answers.iter().map(|answer| answer.count).max();
        !self.open && answer.count > 0 && Some(answer.count) == most
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PollAnswerItem {
    pub id: u32,
    pub emoji: Option<String>,
    pub image: Option<String>,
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
            let emoji = answer.poll_media.emoji.as_ref();
            let image = emoji.and_then(|emoji| {
                let id = emoji.id?;
                Some(markdown::Emoji::url_for(id.get(), emoji.animated))
            });
            let share = u64::from(count) * 100 / u64::from(total.max(1));
            PollAnswerItem {
                id: answer.answer_id,
                emoji: emoji
                    .filter(|emoji| emoji.id.is_none())
                    .and_then(|emoji| emoji.name.clone()),
                image,
                label: answer.poll_media.text.clone().unwrap_or_default(),
                count,
                percent: u8::try_from(share).unwrap_or(100),
                mine,
            }
        })
        .collect();
    let time = match ends {
        _ if !open => "Poll closed".to_owned(),
        Some(ends) => time_left(ends.saturating_sub(now_ms)),
        None => "No end date".to_owned(),
    };
    PollItem {
        question: poll.question.text.clone().unwrap_or_default(),
        answers,
        votes: votes(total),
        time,
        open,
        several: poll.allow_multiselect,
    }
}

pub fn votes(count: u32) -> String {
    match count {
        1 => "1 vote".to_owned(),
        count => format!("{count} votes"),
    }
}

fn time_left(left_ms: u64) -> String {
    let minutes = left_ms.div_ceil(60_000);
    let (amount, unit) = match minutes {
        0..60 => (minutes, "m"),
        60..1440 => (minutes / 60, "h"),
        _ => (minutes / 1440, "d"),
    };
    format!("{amount}{unit} left")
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
                .filter_map(|item| {
                    let media = item.get("media")?;
                    let name = item.get("description").and_then(Value::as_str);
                    let picture = lightbox(media, None, name.unwrap_or("Picture"));
                    Some((media_preview(media)?, picture))
                })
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
    fn contents<'a>(&'a self, texts: &mut Vec<&'a Rendered>, previews: &mut Vec<&'a Preview>) {
        match self {
            Self::Text(rendered) => texts.push(rendered),
            Self::Media(media) => previews.extend(media.iter().map(|(preview, _)| preview)),
            Self::Section {
                items, thumbnail, ..
            } => {
                previews.extend(thumbnail);
                items.iter().for_each(|item| item.contents(texts, previews));
            }
            Self::Container { items, .. } => {
                items.iter().for_each(|item| item.contents(texts, previews))
            }
            Self::Buttons(_) | Self::Select { .. } | Self::File { .. } | Self::Divider => {}
        }
    }
}

impl super::ChannelView {
    pub const ROWS: &str = "message-rows";
    pub const TOP_ROW: &str = "history-top";

    pub fn list_key(&self) -> String {
        format!("messages-{}", self.id)
    }
}

impl MessageItem {
    pub fn counts_from(&self) -> impl Iterator<Item = i64> {
        let embedded = self.embeds.iter().flat_map(|embed| {
            let fields = embed.fields.iter().map(|(_, value)| value);
            embed.description.iter().chain(fields)
        });
        let shown = std::iter::once(&self.formatted).chain(embedded);
        shown.flat_map(|text| text.counts_from.iter().copied())
    }

    pub fn can_delete(&self, channel: &super::ChannelView) -> bool {
        self.own || channel.can_moderate
    }

    pub fn is_voice(&self) -> bool {
        self.attachments
            .iter()
            .any(|item| item.sound.as_ref().is_some_and(|sound| sound.voice))
    }

    pub fn editable(&self) -> bool {
        self.own
            && !self.forwarded
            && self.poll.is_none()
            && !self.is_voice()
            && self.system.is_none()
            && matches!(self.delivery, Delivery::Sent)
    }

    pub fn images(&self, reactors: bool) -> impl Iterator<Item = (Cow<'_, str>, f32)> {
        let people = self
            .avatar
            .iter()
            .chain(self.reply.iter().filter_map(|reply| reply.avatar.as_ref()))
            .chain(
                self.thread
                    .iter()
                    .filter_map(|thread| thread.latest.as_ref()?.avatar.as_ref()),
            )
            .chain(self.author_tag.iter().filter_map(|tag| tag.badge.as_ref()))
            .chain(
                self.reactions
                    .iter()
                    .filter(move |_| reactors)
                    .flat_map(|reaction| &reaction.reactors)
                    .filter_map(|person| person.avatar.as_ref()),
            )
            .map(|url| (Cow::Borrowed(url.as_str()), AVATAR_PT));
        let reactions = self
            .reactions
            .iter()
            .filter_map(|reaction| Some((Cow::Borrowed(reaction.image.as_deref()?), EMOJI_PT)))
            .chain(
                self.poll
                    .iter()
                    .flat_map(|poll| &poll.answers)
                    .filter_map(|answer| Some((Cow::Borrowed(answer.image.as_deref()?), EMOJI_PT))),
            );
        let stickers = self
            .stickers
            .iter()
            .map(|(_, url)| (Cow::Borrowed(url.as_str()), STICKER_PT));
        let (mut texts, mut previews) = (Vec::new(), Vec::new());
        previews.extend(
            self.attachments
                .iter()
                .filter_map(|attachment| attachment.preview.as_ref()),
        );
        for embed in &self.embeds {
            previews.extend(embed.image.iter().chain(&embed.thumbnail));
            texts.extend(embed.description.iter());
            texts.extend(embed.fields.iter().map(|(_, value)| value));
        }
        for item in &self.components {
            item.contents(&mut texts, &mut previews);
        }
        people
            .chain(reactions)
            .chain(stickers)
            .chain(
                std::iter::once(&self.formatted)
                    .chain(texts)
                    .flat_map(Rendered::images)
                    .map(|(url, size)| (Cow::Owned(url), size)),
            )
            .chain(
                previews
                    .into_iter()
                    .map(|preview| (Cow::Borrowed(preview.url.as_str()), preview.longest())),
            )
    }
}

#[cfg(test)]
mod tests;
