use discidium_plugin::Slot;
use rune::{
    Align, Color, Cursor, El, Icon, Side, Tx, auto_grow, col, el, icon, row, text, text_input,
};

use super::controls::{Tone, button, icon_button, menu, menu_item, note, spinner, with_mentions};
use super::pieces::{self, Brush, Buttons};
use crate::icons;
use crate::images::Images;
use crate::palette::{BODY, Palette, SMALL, SMALL_STRONG, TIME, TITLE};
use crate::snapshot::ChannelView;
use crate::state::completion::{Completion, ItemKind};
use crate::state::files::StagedFile;
use crate::state::{ClientScreen, Draft, State};

const STATUS: f32 = 24.0;

fn status_line(client: &ClientScreen, channel: &ChannelView, p: &Palette) -> El {
    let side = match client.characters_left() {
        Some(left) if left < 0 => text(left.to_string()).color(p.danger_text),
        Some(left) => text(left.to_string()).color(p.muted),
        None => text(channel.slowmode.clone().unwrap_or_default()).color(p.faint),
    };
    let mut line = row()
        .key("typing")
        .w_full()
        .h(STATUS)
        .px(8.0)
        .gap(8.0)
        .center_y();
    if client.uploading > 0 {
        line = line
            .child(spinner(12.0, p))
            .child(text("Uploading").font(SMALL_STRONG).color(p.muted));
    }
    line.child(
        text(channel.typing.clone().unwrap_or_default())
            .font(SMALL_STRONG)
            .color(p.muted)
            .truncate()
            .grow(1.0)
            .shrink()
            .min_w(0.0),
    )
    .child(side.font(TIME).key("composer-note"))
}

fn completion_list(completion: &Completion, images: &Images, p: &Palette) -> El {
    col()
        .key("completion")
        .w_full()
        .padding(6.0)
        .mb(8.0)
        .gap(1.0)
        .radius(10.0)
        .fill(p.popover)
        .border(1.0, p.outline)
        .shadow(6.0, 20.0, p.shadow)
        .children(completion.items.iter().enumerate().map(|(index, item)| {
            let mut entry = row()
                .key(format!("completion-{index}"))
                .w_full()
                .h(36.0)
                .px(10.0)
                .gap(10.0)
                .center_y()
                .radius(6.0)
                .fill(if index == completion.index {
                    p.selected
                } else {
                    Color::TRANSPARENT
                })
                .hover(p.hover)
                .cursor(Cursor::Pointer)
                .role("option")
                .label(item.label.clone())
                .on_press(move |s: &mut State| s.pick_completion(index));
            let image = item.avatar.as_deref().and_then(|url| images.get(url));
            entry = match item.kind {
                ItemKind::Person => entry.child(super::avatar(
                    &crate::format::initials(item.label.trim_start_matches('@')),
                    item.seed,
                    24.0,
                    image,
                )),
                ItemKind::Emoji => entry.child(match image {
                    Some(image) => el().size(24.0, 24.0).pixels(image.pixels()),
                    None => el().size(24.0, 24.0).radius(4.0).fill(p.selected),
                }),
                ItemKind::Glyph => entry.child(text(item.tag.as_str()).font(TITLE).color(p.text)),
                ItemKind::Channel | ItemKind::Command | ItemKind::Everyone => entry,
            };
            entry = entry.child(text(item.label.as_str()).font(BODY).color(p.heading));
            if let Some(detail) = &item.detail {
                entry = entry.child(
                    text(detail.as_str())
                        .font(SMALL)
                        .color(p.muted)
                        .truncate()
                        .shrink()
                        .min_w(0.0),
                );
            }
            entry
        }))
}

fn notice_bar(key: &str, message: &str, p: &Palette) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .min_h(super::sidebar::PANEL)
        .px(16.0)
        .py(8.0)
        .gap(12.0)
        .center_y()
        .justify_between()
        .radius(10.0)
        .fill(p.card)
        .child(
            text(message.to_owned())
                .font(BODY)
                .color(p.muted)
                .wrap()
                .shrink(),
        )
}

fn draft_bar(client: &ClientScreen, p: &Palette) -> Option<El> {
    let bar = row()
        .key("draft-bar")
        .w_full()
        .h(38.0)
        .pl(14.0)
        .pr(6.0)
        .gap(6.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.separator);
    let bar = match &client.draft {
        Draft::Message => return None,
        Draft::Edit { .. } => bar.child(icon(&icons::PENCIL, 14.0).color(p.muted)).child(
            text("Editing your message")
                .font(SMALL_STRONG)
                .color(p.text)
                .grow(1.0),
        ),
        Draft::Reply { author, ping, .. } => bar
            .child(icon(&icons::REPLY, 14.0).color(p.muted))
            .child(text("Replying to").font(SMALL).color(p.muted))
            .child(
                text(author.as_str())
                    .font(SMALL_STRONG)
                    .color(p.heading)
                    .truncate()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            )
            .child(
                row()
                    .key("reply-ping")
                    .h(26.0)
                    .px(8.0)
                    .center_y()
                    .radius(6.0)
                    .hover(p.hover)
                    .cursor(Cursor::Pointer)
                    .role("switch")
                    .label("Mention the author")
                    .help(if *ping {
                        "They'll get a notification. Click to turn it off."
                    } else {
                        "They won't get a notification. Click to turn it on."
                    })
                    .checked(*ping)
                    .focusable(true)
                    .on_press(|s: &mut State| s.toggle_reply_ping())
                    .child(
                        text(if *ping { "@ On" } else { "@ Off" })
                            .font(SMALL_STRONG)
                            .color(if *ping { p.link } else { p.faint }),
                    ),
            ),
    };
    Some(
        bar.child(
            icon_button("cancel-draft", "Cancel", &icons::CLOSE, 26.0, p)
                .on_press(|s: &mut State| s.cancel_draft()),
        ),
    )
}

fn staged_card(file: &StagedFile, images: &Images, p: &Palette) -> El {
    let id = file.id;
    let image = file.preview.as_deref().and_then(|key| images.get(key));
    let picture = match image {
        Some(image) => {
            let [width, height] = image.size().unwrap_or([1, 1]);
            let (width, height) = (
                f32::from(u16::try_from(width).unwrap_or(u16::MAX)).max(1.0),
                f32::from(u16::try_from(height).unwrap_or(u16::MAX)).max(1.0),
            );
            let scale = (140.0 / width).min(96.0 / height).min(1.0);
            el().size(width * scale, height * scale)
                .radius(4.0)
                .pixels(image.pixels())
        }
        None => icon(&icons::FILE, 36.0).color(p.muted),
    };
    let mut preview = el().w_full().h(96.0).center().child(picture);
    if image.is_some() {
        preview = preview
            .key(format!("view-staged-{id}"))
            .cursor(Cursor::Pointer)
            .role("button")
            .label(format!("View {}", file.name))
            .focusable(true)
            .on_press(move |s: &mut State| s.open_staged(id));
    }
    if file.spoiler {
        preview = preview.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .radius(4.0)
                .fill(p.card.alpha(0.85))
                .child(
                    row()
                        .h(26.0)
                        .px(10.0)
                        .center()
                        .radius(13.0)
                        .fill(p.scrim)
                        .child(text("Spoiler").font(SMALL_STRONG).color(Color::WHITE)),
                ),
        );
    }
    col()
        .key(format!("staged-{id}"))
        .w(168.0)
        .padding(8.0)
        .gap(6.0)
        .radius(8.0)
        .fill(p.card)
        .child(preview)
        .child(
            text(file.name.as_str())
                .font(SMALL_STRONG)
                .color(p.text)
                .truncate_middle(),
        )
        .children(file.size.map(|size| {
            text(crate::format::file_size(size))
                .font(TIME)
                .color(p.faint)
        }))
        .child(tray_switch(
            format!("spoiler-{id}"),
            if file.spoiler {
                "Marked as a spoiler. Click to undo."
            } else {
                "Mark as a spoiler"
            },
            if file.spoiler {
                &icons::EYE_OFF
            } else {
                &icons::EYE
            },
            (file.spoiler, 40.0),
            p,
            move |s| s.toggle_spoiler(id),
        ))
        .child(name_switch(file, p))
        .child(
            icon_button(
                format!("unstage-{id}"),
                "Remove attachment",
                &icons::TRASH,
                28.0,
                p,
            )
            .fill(p.popover)
            .pin(None, Some(6.0), Some(6.0), None)
            .on_press(move |s: &mut State| s.unstage(id)),
        )
}

fn tray_switch(
    key: String,
    label: &str,
    glyph: &'static Icon,
    (on, right): (bool, f32),
    p: &Palette,
    change: impl Fn(&mut State) + 'static,
) -> El {
    icon_button(key, label, glyph, 28.0, p)
        .role("switch")
        .checked(on)
        .fill(p.popover)
        .pin(None, Some(6.0), Some(right), None)
        .on_press(change)
}

fn name_switch(file: &StagedFile, p: &Palette) -> El {
    let id = file.id;
    let hidden = file.is_hidden();
    let label = if hidden {
        "Hiding the file name. Click to send the real one."
    } else {
        "Sending the real file name. Click to hide it."
    };
    tray_switch(
        format!("file-name-{id}"),
        label,
        if hidden {
            &icons::INCOGNITO
        } else {
            &icons::INCOGNITO_OFF
        },
        (hidden, 74.0),
        p,
        move |s| s.toggle_file_name(id),
    )
}

fn typing_switch(silent: bool, p: &Palette) -> El {
    let (label, glyph) = if silent {
        ("Hiding that you're typing", &icons::KEYBOARD_OFF)
    } else {
        ("Showing that you're typing", &icons::KEYBOARD)
    };
    icon_button("typing-button", label, glyph, 36.0, p)
        .role("switch")
        .checked(!silent)
        .on_press(|s: &mut State| s.toggle_silent_typing())
}

pub(super) fn staged_files(s: &State, files: &[StagedFile], p: &Palette) -> Option<El> {
    (!files.is_empty()).then(|| {
        row()
            .key("staged-files")
            .w_full()
            .padding(12.0)
            .gap(10.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
            .scroll_x()
            .children(files.iter().map(|file| staged_card(file, &s.images, p)))
    })
}

pub const FIELD: &str = "composer";

fn input(s: &State, client: &ClientScreen, channel: &ChannelView, p: &Palette) -> El {
    let spellcheck = s.settings.spellcheck;
    let unchecked = if spellcheck {
        s.spelling.unchecked(&client.composer.text)
    } else {
        Vec::new()
    };
    let field = text_input(&client.composer, BODY)
        .key(FIELD)
        .label(channel.placeholder.clone())
        .placeholder(channel.placeholder.as_str(), p.faint)
        .color(p.text)
        .w_full()
        .spellcheck(spellcheck)
        .spellcheck_skip(unchecked)
        .on_spellcheck(spellcheck, |s: &mut State, on, _tx: &mut Tx| {
            s.change_settings(|settings| settings.spellcheck = on);
        })
        .on_edit(|s: &mut State| s.composer_field())
        .on_input_change(|s: &mut State, _tx: &mut Tx| s.composer_changed())
        .on_input_paste(
            |s: &mut State, content: &rune::ClipboardContent, _tx: &mut Tx| s.paste(content),
        )
        .on_input_selection(|s: &mut State, _tx: &mut Tx| s.composer_changed())
        .on_input_key(|s: &mut State, event: &rune::KeyEvent, tx: &mut Tx| {
            s.completion_key(&event.key)
                || (event.key == rune::Key::Up && !event.mods.alt && s.edit_last())
                || s.input_shortcut(event, tx)
        })
        .on_submit(|s: &mut State, _tx| s.send())
        .on_hover_offset(|s: &mut State, at, tx: &mut Tx| {
            s.point_in_message_box(at);
            tx.live_only();
        })
        .on_pill_press(|s: &mut State, tag, _press, _tx: &mut Tx| s.press_mention(tag));
    let field = with_mentions(field, &client.composer, s, p);
    let most = if client.composer.text.is_empty() {
        1
    } else {
        12
    };
    auto_grow(field, 1, most)
}

fn tools(s: &State, client: &ClientScreen, channel: &ChannelView, p: &Palette) -> El {
    let editing = matches!(client.draft, Draft::Edit { .. });
    let ready = !client.composer.text.trim().is_empty() || !client.files.is_empty();
    let extras = pieces::draw(&s.plugins, &Slot::ComposerTools);
    let mut tools = row()
        .py(10.0)
        .gap(2.0)
        .center_y()
        .children(extras.paint(&Brush {
            place: "composer".to_owned(),
            buttons: Buttons::Composer,
            words: &|text| note(text, p),
            images: &s.images,
            ring: p.input,
            p,
        }));
    if extras.replaces() {
        return tools;
    }
    if s.settings.typing_button && !editing {
        tools = tools.child(typing_switch(s.settings.silent_typing, p));
    }
    if !ready && !editing && channel.can_record {
        tools = tools.child(super::recorder::start_button(p));
    }
    tools
        .child(
            icon_button(
                "emoji-button",
                "GIFs, stickers and emoji",
                &icons::EMOJI,
                36.0,
                p,
            )
            .on_press(|s: &mut State| s.toggle_picker()),
        )
        .child(el().size(1.0, 24.0).mx(4.0).fill(p.outline))
        .child(
            el().key("send-button")
                .size(36.0, 36.0)
                .radius(8.0)
                .center()
                .hover(p.hover)
                .cursor(Cursor::Pointer)
                .role("button")
                .label("Send message")
                .help("Send message")
                .focusable(true)
                .on_press(|s: &mut State| {
                    s.send();
                    s.focus_composer();
                })
                .child(icon(&icons::SEND, 20.0).color(if ready { p.link } else { p.faint })),
        )
}

pub(super) fn attach_menu(client: &ClientScreen, p: &Palette) -> Option<El> {
    let channel = client.snapshot.channel.as_ref()?;
    client.attach_menu.then(|| {
        menu("attach-menu", p)
            .label("Add to your message")
            .modal(true, |s: &mut State| s.close_attach())
            .children(channel.can_attach.then(|| {
                menu_item("attach-files", "Upload files", Some(&icons::FILE), false, p).on_press(
                    |s: &mut State, tx: &mut Tx| {
                        s.close_attach();
                        s.choose_files(tx);
                    },
                )
            }))
            .child(
                menu_item("attach-poll", "Create a poll", Some(&icons::POLL), false, p)
                    .on_press(|s: &mut State| s.open_poll()),
            )
            .anchored("attach", Side::Top, Align::Start, 8.0)
    })
}

pub(super) fn view(s: &State, client: &ClientScreen, channel: &ChannelView, p: &Palette) -> El {
    let images = &s.images;
    let area = col().key("composer-area").w_full().px(8.0).pb(8.0);
    let quiet = || el().h(STATUS);
    if channel.joinable {
        return area.child(quiet()).child(
            notice_bar("thread-join-bar", "Join this thread to send messages.", p).child(
                button("join-thread", "Join thread", Tone::Primary, p)
                    .on_press(|s: &mut State| s.join_thread()),
            ),
        );
    }
    if let Some(silenced) = &channel.silenced {
        return area
            .child(quiet())
            .child(notice_bar("timed-out", silenced, p));
    }
    if !channel.can_send {
        return area.child(quiet()).child(notice_bar(
            "read-only",
            "You don't have permission to send messages in this channel.",
            p,
        ));
    }
    let editing = matches!(client.draft, Draft::Edit { .. });
    if let Some(note) = client
        .voice_note
        .as_ref()
        .filter(|note| note.channel == channel.id)
    {
        return area.child(status_line(client, channel, p)).child(
            col()
                .key("composer-box")
                .w_full()
                .radius(10.0)
                .fill(p.input)
                .border(1.0, p.separator)
                .children(draft_bar(client, p))
                .child(super::recorder::view(note, p)),
        );
    }
    let mut bar = row()
        .key("composer-line")
        .w_full()
        .px(8.0)
        .gap(4.0)
        .items_end();
    bar = if (channel.can_attach || channel.can_poll) && !editing {
        bar.child(
            el().py(10.0).child(
                icon_button("attach", "Add to your message", &icons::PLUS, 36.0, p)
                    .on_press(|s: &mut State, tx: &mut Tx| s.open_attach(tx)),
            ),
        )
    } else {
        bar.child(el().w(4.0))
    };
    bar = bar
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .py(17.5)
                .child(input(s, client, channel, p)),
        )
        .child(tools(s, client, channel, p));
    area.child(status_line(client, channel, p))
        .children(
            client
                .completion
                .as_ref()
                .map(|completion| completion_list(completion, images, p)),
        )
        .child(
            col()
                .key("composer-box")
                .on_background_press(State::focus_composer)
                .cursor(Cursor::Text)
                .w_full()
                .radius(10.0)
                .fill(p.input)
                .border(1.0, p.separator)
                .children(draft_bar(client, p))
                .children(staged_files(s, &client.files, p))
                .child(bar),
        )
}
