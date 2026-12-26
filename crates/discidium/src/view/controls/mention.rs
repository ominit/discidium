use std::collections::HashMap;
use std::ops::Range;

use rune::{Color, El, InlineImage, PillStyle, Pixels, TextEdit};

use crate::images::Images;
use crate::markdown::{Emoji, Style};
use crate::palette::Palette;
use crate::snapshot::CacheNames;
use crate::state::State;
use crate::state::completion::inside;
use crate::view::discord_color;

fn chip(color: Option<Color>, p: &Palette) -> PillStyle {
    PillStyle::new()
        .bg(color.map_or_else(|| p.accent.alpha(0.3), |color| color.alpha(0.16)))
        .fg(color.unwrap_or(p.mention))
        .radius(4.0)
        .margin_x(0.0)
        .pad_x(3.0)
}

fn ink(style: Style, role_colors: bool) -> Option<Color> {
    let shown = role_colors || matches!(style, Style::Mention(_));
    let (Style::Mention(color) | Style::PersonMention(color)) = style else {
        return None;
    };
    color.filter(|_| shown).and_then(discord_color)
}

pub(in crate::view) fn mention(
    text: El,
    range: Range<usize>,
    style: Style,
    face: Option<&Pixels>,
    role_colors: bool,
    p: &Palette,
) -> El {
    let chip = chip(ink(style, role_colors), p);
    match face {
        Some(face) => text.pill_with_image(range, chip, face.clone()),
        None => text.pill(range, chip),
    }
}

fn emoji(edit: &TextEdit, images: &Images) -> HashMap<String, Pixels> {
    let drawn = edit.pills().filter_map(|(_, tag)| {
        let url = Emoji::parse(inside(tag)?)?.url();
        Some((tag.to_owned(), images.get(&url)?.pixels().clone()))
    });
    drawn.collect()
}

pub(in crate::view) fn with_mentions(field: El, edit: &TextEdit, s: &State, p: &Palette) -> El {
    let Some(client) = s.client() else {
        return field;
    };
    let plain = chip(None, p);
    let cache = client.session.cache();
    let guild = client
        .channel
        .and_then(|channel| cache.channel(channel))
        .and_then(|channel| channel.guild_id);
    let lookup = CacheNames::new(&cache, guild);
    let names = lookup.names();
    let chips: HashMap<String, PillStyle> = edit
        .pills()
        .filter_map(|(_, tag)| {
            let style = names.mention_style(inside(tag)?);
            Some((tag.to_owned(), chip(ink(style, s.settings.role_colors), p)))
        })
        .collect();
    drop(lookup);
    drop(cache);
    let faces: HashMap<String, Pixels> = client
        .mentioned_faces(edit)
        .into_iter()
        .filter_map(|(tag, url)| Some((tag, s.images.face(&url)?.clone())))
        .collect();
    let emoji = emoji(edit, &s.images);
    field
        .pill_style(move |tag| chips.get(tag).copied().unwrap_or(plain))
        .pill_image(move |tag| faces.get(tag).cloned())
        .pill_inline_image(move |tag| {
            let pixels = emoji.get(tag)?;
            Some(InlineImage::new(pixels.clone(), 20.0, 16.0, 4.0))
        })
}
