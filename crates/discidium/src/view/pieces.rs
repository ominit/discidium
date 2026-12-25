use discidium_plugin::{Face, Node, Piece, Slot, Tone};
use rune::{Color, Cursor, El, Side, Tx, col, el, icon, row, text};

use super::avatar;
use super::controls::{icon_button, menu_item};
use crate::icons;
use crate::images::Images;
use crate::palette::{BODY, BODY_STRONG, LABEL, Palette, SMALL, SMALL_STRONG};
use crate::plugins::Plugins;
use crate::state::{Pressed, State};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Buttons {
    Tools,
    Composer,
    Menu,
    Inline,
}

pub(super) struct Brush<'a> {
    pub place: String,
    pub buttons: Buttons,
    pub words: &'a dyn Fn(&str) -> El,
    pub images: &'a Images,
    pub ring: Color,
    pub p: &'a Palette,
}

pub(super) struct Drawn<'a>(Vec<(&'a str, Piece)>);

pub(super) fn draw<'a>(plugins: &'a Plugins, slot: &Slot<'_>) -> Drawn<'a> {
    Drawn(plugins.draw(slot))
}

impl Drawn<'_> {
    pub(super) const fn none() -> Self {
        Self(Vec::new())
    }

    pub(super) fn replaces(&self) -> bool {
        self.0
            .iter()
            .any(|(_, piece)| matches!(piece, Piece::Replace(_)))
    }

    pub(super) fn paint(&self, brush: &Brush<'_>) -> Vec<El> {
        let replacement = self.0.iter().rev().find_map(|(plugin, piece)| match piece {
            Piece::Replace(nodes) => Some((*plugin, nodes)),
            Piece::Add(_) => None,
        });
        let added = self.0.iter().filter_map(|(plugin, piece)| match piece {
            Piece::Add(nodes) => Some((*plugin, nodes)),
            Piece::Replace(_) => None,
        });
        replacement
            .into_iter()
            .chain(added)
            .flat_map(|(plugin, nodes)| brush.nodes(plugin, nodes))
            .collect()
    }
}

impl Brush<'_> {
    fn nodes(&self, plugin: &str, nodes: &[Node]) -> Vec<El> {
        nodes.iter().map(|node| self.node(plugin, node)).collect()
    }

    fn node(&self, plugin: &str, node: &Node) -> El {
        let p = self.p;
        match node {
            Node::Text { text: words, tone } => {
                let (font, color) = match tone {
                    Tone::Normal => (BODY, p.text),
                    Tone::Quiet => (SMALL, p.muted),
                    Tone::Strong => (BODY_STRONG, p.heading),
                };
                text(words.as_str()).font(font).color(color).wrap_anywhere()
            }
            Node::Markdown { text } => (self.words)(text),
            Node::Button { label, icon, press } => {
                self.button(plugin, label, icon.as_deref(), press)
            }
            Node::Row { children } => row()
                .gap(8.0)
                .center_y()
                .flex_wrap()
                .children(self.nodes(plugin, children)),
            Node::Column { children } => col().gap(4.0).children(self.nodes(plugin, children)),
            Node::People { people, more } => self.people(people, *more),
        }
    }

    fn button(&self, plugin: &str, label: &str, glyph: Option<&str>, press: &str) -> El {
        let p = self.p;
        let key = format!("{plugin}-{}-{press}", self.place);
        let glyph = glyph.map(|name| icons::named(name).unwrap_or(&icons::PUZZLE));
        let drawn = match self.buttons {
            Buttons::Tools => icon_button(
                key,
                label,
                glyph.unwrap_or(&icons::PUZZLE),
                super::message::TOOL,
                p,
            )
            .radius(6.0)
            .focusable(false)
            .help_side(Side::Top),
            Buttons::Composer => icon_button(key, label, glyph.unwrap_or(&icons::PUZZLE), 36.0, p),
            Buttons::Menu => menu_item(key, label, glyph, false, p),
            Buttons::Inline => row()
                .key(key)
                .h(28.0)
                .px(10.0)
                .gap(6.0)
                .center_y()
                .radius(8.0)
                .fill(p.chip)
                .hover(p.chip_hover)
                .press(p.selected)
                .cursor(Cursor::Pointer)
                .role("button")
                .label(label.to_owned())
                .focusable(true)
                .children(glyph.map(|glyph| icon(glyph, 16.0).color(p.muted)))
                .child(text(label.to_owned()).font(SMALL_STRONG).color(p.text)),
        };
        let (plugin, press) = (plugin.to_owned(), press.to_owned());
        drawn.on_press(move |s: &mut State| s.press_plugin(&plugin, &press))
    }

    fn people(&self, people: &[Face], more: u32) -> El {
        let faces = people.iter().enumerate().map(|(at, person)| {
            let ring = (at > 0).then_some(self.ring);
            self.person(person, ring)
        });
        row()
            .pl(3.0)
            .center_y()
            .children(faces)
            .children((more > 0).then(|| {
                text(format!("+{more}"))
                    .font(LABEL)
                    .color(self.p.faint)
                    .ml(4.0)
            }))
    }

    fn person(&self, person: &Face, ring: Option<Color>) -> El {
        let id = person.id;
        let image = person
            .avatar
            .as_deref()
            .and_then(|url| self.images.get(url));
        el().key(format!("person-{}-{id}", self.place))
            .size(24.0, 24.0)
            .center()
            .radius(12.0)
            .fill(ring.unwrap_or(Color::TRANSPARENT))
            .ml(if ring.is_some() { -8.0 } else { 0.0 })
            .cursor(Cursor::Pointer)
            .role("button")
            .label(person.name.clone())
            .help(person.name.clone())
            .on_press(move |s: &mut State, tx: &mut Tx| s.open_profile(id, Pressed::of(tx)))
            .child(avatar(&person.initials, id.get(), 21.0, image))
    }
}
