use std::sync::mpsc::Sender;

use discidium_core::Cache;
use discidium_core::model::{ChannelId, Message};

use crate::clock::Today;
use crate::format::render_content;
use crate::snapshot::CacheNames;

use crate::state::{Inbox, Wake};

const BODY_LIMIT: usize = 200;
const CALL_MESSAGE: u8 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alert {
    pub id: String,
    pub channel: ChannelId,
    pub title: String,
    pub body: String,
}

pub fn alert_for(cache: &Cache, message: &Message, today: &Today) -> Option<Alert> {
    if message.kind == CALL_MESSAGE || !cache.should_alert(message) {
        return None;
    }
    let channel = cache.channel(message.channel_id)?;

    let author = cache
        .user(message.author.id)
        .unwrap_or(&message.author)
        .display_name()
        .to_owned();
    let title = if channel.kind.is_private() && channel.recipient_ids.len() <= 1 {
        author
    } else {
        format!("{author} in {}", cache.channel_label(channel))
    };
    let body = render_content(
        &message.content,
        &CacheNames::new(cache, channel.guild_id)
            .with_times(today)
            .names(),
    );
    let mut body: String = body.chars().take(BODY_LIMIT).collect();
    if body.is_empty() && !message.attachments.is_empty() {
        body = "Sent an attachment".to_owned();
    }
    if body.is_empty() && !message.sticker_items.is_empty() {
        body = "Sent a sticker".to_owned();
    }

    Some(Alert {
        id: message.id.to_string(),
        channel: message.channel_id,
        title,
        body,
    })
}

pub fn withdraw(id: String) {
    std::thread::spawn(move || rune_notify::remove(&[id.as_str()]));
}

pub fn post(alert: Alert) {
    std::thread::spawn(move || {
        rune_notify::post(
            &rune_notify::Notification::new(alert.id, alert.title)
                .body(alert.body)
                .info("channel", alert.channel.to_string()),
        );
    });
}

pub fn on_click(inbox: Sender<Inbox>, wake: Wake) {
    rune_notify::on_click(move |click| {
        let Some(channel) = click.get("channel").and_then(|id| id.parse().ok()) else {
            return;
        };
        if inbox.send(Inbox::OpenChannel(channel)).is_ok() {
            wake();
        }
    });
}

#[cfg(test)]
mod tests;
