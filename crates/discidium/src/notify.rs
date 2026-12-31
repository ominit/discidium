use std::collections::BTreeMap;
use std::sync::LazyLock;
use std::sync::mpsc::{Sender, channel};

use discidium_core::model::{ChannelKind, Message};
use discidium_core::{Cache, SessionId};
use rune::image::Image;
use rune_notify::{Click, Notification, NotificationImage};

use crate::clock::Today;
use crate::images::Images;
use crate::state::calls::Incoming;
use crate::state::{ClientScreen, Inbox, Wake};

mod preview;

const CALL_MESSAGE: u8 = 3;
const ACCEPT: &str = "accept";
const DECLINE: &str = "decline";

pub enum CallAction {
    Accept,
    Decline,
}

pub fn post_message(client: &ClientScreen, message: &Message, images: &Images, window: u64) {
    let cache = client.session.cache();
    let Some(alert) = alert_for(&cache, message, &client.today()) else {
        return;
    };
    let avatar = cache
        .user(message.author.id)
        .unwrap_or(&message.author)
        .avatar_url(crate::snapshot::AVATAR_SIZE);
    drop(cache);
    let portrait = avatar.as_deref().and_then(|url| images.get(url));
    post(alert, portrait, window, client.session.id());
}

fn alert_for(cache: &Cache, message: &Message, today: &Today) -> Option<Notification> {
    if message.kind == CALL_MESSAGE || !cache.should_alert(message) {
        return None;
    }
    let channel = cache.channel(message.channel_id)?;

    let author = channel
        .guild_id
        .and_then(|guild| cache.nickname(guild, message.author.id))
        .unwrap_or_else(|| {
            cache
                .user(message.author.id)
                .unwrap_or(&message.author)
                .display_name()
        });
    let title = if channel.kind == ChannelKind::Dm {
        author.to_owned()
    } else if channel.kind == ChannelKind::GroupDm {
        format!("{author} in {}", cache.channel_label(channel))
    } else {
        let name = cache.channel_label(channel);
        match channel
            .guild_id
            .and_then(|id| cache.guild(id))
            .and_then(|guild| guild.name.as_deref())
        {
            Some(server) => format!("{author} in #{name} · {server}"),
            None => format!("{author} in #{name}"),
        }
    };
    Some(
        Notification::new(message.id.to_string(), title)
            .body(preview::body(cache, message, today))
            .group(format!("{}:{}", cache.me()?.id, channel.id))
            .info("channel", channel.id.to_string()),
    )
}

pub fn incoming(call: &Incoming) -> Notification {
    Notification::new(&call.notice, call.title())
        .body(call.detail())
        .info("channel", call.channel.to_string())
        .action(ACCEPT, "Accept")
        .action(DECLINE, "Decline")
}

fn with_portrait(notification: Notification, avatar: Option<&Image>) -> Notification {
    match avatar.and_then(Image::to_rgba) {
        Some((width, height, pixels)) => {
            notification.avatar(NotificationImage::rgba(width, height, pixels))
        }
        None => notification,
    }
}

enum Delivery {
    Post(Box<Notification>, Option<Image>),
    Withdraw(String),
}

static DELIVERY: LazyLock<Sender<Delivery>> = LazyLock::new(|| {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for delivery in rx {
            match delivery {
                Delivery::Post(notification, avatar) => {
                    rune_notify::post(&with_portrait(*notification, avatar.as_ref()));
                }
                Delivery::Withdraw(id) => rune_notify::remove(&[&id]),
            }
        }
    });
    tx
});

pub fn withdraw(id: String) {
    let _ = DELIVERY.send(Delivery::Withdraw(id));
}

static INSTANCE: LazyLock<String> = LazyLock::new(|| fastrand::u128(..).to_string());

pub fn post(notification: Notification, avatar: Option<&Image>, window: u64, session: SessionId) {
    let notification = notification
        .info("instance", INSTANCE.clone())
        .info("window", window.to_string())
        .info("session", session.to_string());
    let _ = DELIVERY.send(Delivery::Post(Box::new(notification), avatar.cloned()));
}

pub fn clicked(click: Click) -> Option<Inbox> {
    let action = match click.action() {
        Some(ACCEPT) => CallAction::Accept,
        Some(DECLINE) => CallAction::Decline,
        Some(_) => return None,
        None => {
            return Some(Inbox::OpenChannel {
                session: click.get("session")?.parse().ok()?,
                channel: click.get("channel")?.parse().ok()?,
                activation: click.activation_token().map(str::to_owned),
            });
        }
    };
    Some(Inbox::CallAction {
        notice: click.id,
        action,
    })
}

fn route(destinations: &BTreeMap<u64, (Sender<Inbox>, Wake)>, click: Click) {
    if click.get("instance") == Some(INSTANCE.as_str())
        && let Some(window) = click.get("window").and_then(|value| value.parse().ok())
        && let Some((inbox, wake)) = destinations.get(&window)
        && let Some(message) = clicked(click)
        && inbox.send(message).is_ok()
    {
        wake();
    }
}

pub fn on_click(destinations: BTreeMap<u64, (Sender<Inbox>, Wake)>) {
    rune_notify::on_click(move |click| route(&destinations, click));
}

#[cfg(test)]
mod tests;
