use discidium_core::model::{ChannelKind, UserId};
use rune::{El, col, row, text};

use super::controls::{Tone, button, dialog};
use super::message::small_rendered;
use crate::images::Images;
use crate::palette::{BODY, NAME, Palette, TIME, TITLE};
use crate::state::{ClientScreen, Confirm, State};

struct Question {
    title: String,
    detail: String,
    action: &'static str,
    preview: Option<El>,
}

fn name_of(client: &ClientScreen, user: UserId) -> String {
    client.session.cache().user(user).map_or_else(
        || "this person".to_owned(),
        |user| user.display_name().to_owned(),
    )
}

fn question(client: &ClientScreen, asked: Confirm, images: &Images, p: &Palette) -> Question {
    match asked {
        Confirm::Delete(message) => Question {
            title: "Delete message".to_owned(),
            detail: "This deletes it for everyone. You can't undo it.".to_owned(),
            action: "Delete",
            preview: client.message(message).map(|message| {
                col()
                    .w_full()
                    .max_h(180.0)
                    .padding(12.0)
                    .gap(4.0)
                    .radius(8.0)
                    .fill(p.chat)
                    .border(1.0, p.separator)
                    .clip_rounded(8.0)
                    .child(
                        row()
                            .gap(8.0)
                            .center_y()
                            .child(text(message.author.as_str()).font(NAME).color(p.heading))
                            .child(text(message.time.as_str()).font(TIME).color(p.faint)),
                    )
                    .child(small_rendered(&message.formatted, images, p))
            }),
        },
        Confirm::EndPoll(_) => Question {
            title: "End poll".to_owned(),
            detail: "Nobody can vote after this, and everyone sees the result.".to_owned(),
            action: "End poll",
            preview: None,
        },
        Confirm::HandOver(_, user) => Question {
            title: format!("Make {} the owner", name_of(client, user)),
            detail: "Only they can remove people after this. You can't take it back yourself."
                .to_owned(),
            action: "Hand over",
            preview: None,
        },
        Confirm::RemoveFromGroup(_, user) => Question {
            title: format!("Remove {}", name_of(client, user)),
            detail: "They leave the group and stop seeing its messages.".to_owned(),
            action: "Remove",
            preview: None,
        },
        Confirm::Leave(guild) => {
            let name = client
                .session
                .cache()
                .guild(guild)
                .and_then(|guild| guild.name.clone())
                .unwrap_or_else(|| "this server".to_owned());
            Question {
                title: format!("Leave {name}"),
                detail: "You'll need a new invite to come back.".to_owned(),
                action: "Leave server",
                preview: None,
            }
        }
        Confirm::DeleteRole(guild, role) => {
            let name = client
                .session
                .cache()
                .roles(guild)
                .into_iter()
                .find(|known| known.id == role)
                .map_or_else(|| "this role".to_owned(), |role| role.name.clone());
            Question {
                title: format!("Delete the role {name}"),
                detail: "Everyone who has it loses it, along with its permissions. You can't undo this."
                    .to_owned(),
                action: "Delete role",
                preview: None,
            }
        }
        Confirm::DeleteChannel(channel) => {
            let cache = client.session.cache();
            let (name, category) = cache.channel(channel).map_or_else(
                || ("this channel".to_owned(), false),
                |channel| {
                    (
                        cache.channel_label(channel),
                        channel.kind == ChannelKind::Category,
                    )
                },
            );
            drop(cache);
            Question {
                title: format!("Delete {name}"),
                detail: if category {
                    "Its channels stay and move out of the category. You can't undo this."
                } else {
                    "This deletes the channel and all its messages for everyone. You can't undo it."
                }
                .to_owned(),
                action: "Delete",
                preview: None,
            }
        }
        Confirm::Unfriend(user) => Question {
            title: format!("Remove {} as a friend", name_of(client, user)),
            detail: "They won't be told. You'd have to send a new request to be friends again."
                .to_owned(),
            action: "Remove friend",
            preview: None,
        },
        Confirm::Block(user) => {
            Question {
                title: format!("Block {}", name_of(client, user)),
                detail: "They won't be able to message you, and Discidium hides their messages in servers you share. If you're friends, this also removes them."
                    .to_owned(),
                action: "Block",
                preview: None,
            }
        }
    }
}

pub(super) fn view(client: &ClientScreen, images: &Images, p: &Palette) -> Option<El> {
    let question = question(client, client.confirm?, images, p);
    let card = col()
        .w(440.0)
        .padding(20.0)
        .gap(12.0)
        .child(
            text(question.title.as_str())
                .font(TITLE)
                .color(p.heading)
                .wrap(),
        )
        .child(text(question.detail).font(BODY).color(p.muted).wrap())
        .children(question.preview)
        .child(
            row()
                .w_full()
                .pt(8.0)
                .gap(8.0)
                .justify_end()
                .child(
                    button("confirm-cancel", "Cancel", Tone::Secondary, p)
                        .on_press(|s: &mut State| s.close_confirm()),
                )
                .child(
                    button("confirm-yes", question.action, Tone::Danger, p)
                        .on_press(|s: &mut State| s.confirm()),
                ),
        );
    Some(dialog(
        "confirm",
        &question.title,
        p,
        |s: &mut State| s.close_confirm(),
        card,
    ))
}
