use std::sync::mpsc::Sender;

use discidium_core::Cache;
use discidium_core::model::{ChannelId, Message};

use crate::format::{Names, render_content};

use crate::state::{Inbox, Wake};

const BODY_LIMIT: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alert {
    pub id: String,
    pub channel: ChannelId,
    pub title: String,
    pub body: String,
}

pub fn alert_for(cache: &Cache, message: &Message) -> Option<Alert> {
    let me = cache.me()?;
    if message.author.id == me.id {
        return None;
    }
    let channel = cache.channel(message.channel_id)?;
    let mentioned =
        message.mention_everyone || message.mentions.iter().any(|user| user.id == me.id);
    if !channel.kind.is_private() && !mentioned {
        return None;
    }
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
    let user = |id| cache.user(id).map(|user| user.display_name().to_owned());
    let channel_name = |id| {
        cache
            .channel(id)
            .map(|channel| cache.channel_label(channel))
    };
    let role = |id| {
        channel
            .guild_id
            .and_then(|guild| cache.guild(guild))
            .and_then(|info| info.roles.iter().find(|role| role.id == id))
            .map(|role| role.name.clone())
    };
    let body = render_content(
        &message.content,
        &Names {
            user: &user,
            channel: &channel_name,
            role: &role,
        },
    );
    let mut body: String = body.chars().take(BODY_LIMIT).collect();
    if body.is_empty() && !message.attachments.is_empty() {
        body = "Sent an attachment".to_owned();
    }
    Some(Alert {
        id: message.id.to_string(),
        channel: message.channel_id,
        title,
        body,
    })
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
