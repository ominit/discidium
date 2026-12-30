use std::collections::BTreeMap;
use std::sync::LazyLock;
use std::sync::mpsc::{Sender, channel};

use discidium_core::model::Message;
use discidium_core::{Cache, SessionId};
use rune_notify::{Click, Notification};

use crate::clock::Today;
use crate::format::render_content;
use crate::snapshot::CacheNames;
use crate::state::calls::Incoming;
use crate::state::{Inbox, Wake};

const BODY_LIMIT: usize = 200;
const CALL_MESSAGE: u8 = 3;
const ACCEPT: &str = "accept";
const DECLINE: &str = "decline";

pub enum CallAction {
    Accept,
    Decline,
}

pub fn alert_for(cache: &Cache, message: &Message, today: &Today) -> Option<Notification> {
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

    Some(
        Notification::new(message.id.to_string(), title)
            .body(body)
            .info("channel", message.channel_id.to_string()),
    )
}

pub fn incoming(call: &Incoming) -> Notification {
    Notification::new(&call.notice, call.title())
        .body(call.detail())
        .info("channel", call.channel.to_string())
        .action(ACCEPT, "Accept")
        .action(DECLINE, "Decline")
}

enum Delivery {
    Post(Box<Notification>),
    Withdraw(String),
}

static DELIVERY: LazyLock<Sender<Delivery>> = LazyLock::new(|| {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for delivery in rx {
            match delivery {
                Delivery::Post(notification) => {
                    rune_notify::post(&notification);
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

pub fn post(notification: Notification, window: u64, session: SessionId) {
    let notification = notification
        .info("instance", INSTANCE.clone())
        .info("window", window.to_string())
        .info("session", session.to_string());
    let _ = DELIVERY.send(Delivery::Post(Box::new(notification)));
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
