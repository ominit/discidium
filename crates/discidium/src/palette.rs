use rune::Color;
use rune::color::hex;
use rune::tok::TextStyle;

use discidium_core::model::Status;

pub struct Palette {
    pub rail: Color,
    pub sidebar: Color,
    pub chat: Color,
    pub input: Color,
    pub hover: Color,
    pub selected: Color,
    pub separator: Color,
    pub separator_line: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub link: Color,
    pub danger: Color,
    pub online: Color,
    pub idle: Color,
    pub dnd: Color,
    pub offline: Color,
}

fn color(code: &str) -> Color {
    hex(code).unwrap_or(Color::WHITE)
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            rail: color("#1e1f22"),
            sidebar: color("#2b2d31"),
            chat: color("#313338"),
            input: color("#383a40"),
            hover: color("#ffffff0f"),
            selected: color("#ffffff1f"),
            separator: color("#1f2023"),
            separator_line: color("#3f4147"),
            text: color("#dbdee1"),
            muted: color("#949ba4"),
            faint: color("#6d737d"),
            accent: color("#5865f2"),
            link: color("#00a8fc"),
            danger: color("#f23f43"),
            online: color("#23a55a"),
            idle: color("#f0b232"),
            dnd: color("#f23f43"),
            offline: color("#80848e"),
        }
    }

    pub const fn status(&self, status: Status) -> Color {
        match status {
            Status::Online => self.online,
            Status::Idle => self.idle,
            Status::Dnd => self.dnd,
            Status::Invisible | Status::Offline | Status::Unknown => self.offline,
        }
    }
}

pub const BODY: TextStyle = TextStyle::new(15.0, 400.0);
pub const NAME: TextStyle = TextStyle::new(15.0, 600.0);
pub const TITLE: TextStyle = TextStyle::new(16.0, 600.0);
pub const SMALL: TextStyle = TextStyle::new(12.0, 400.0);
pub const LABEL: TextStyle = TextStyle::new(12.0, 600.0);
pub const CHANNEL: TextStyle = TextStyle::new(15.0, 500.0);
pub const BADGE: TextStyle = TextStyle::new(11.0, 700.0);
pub const CHANNEL_UNREAD: TextStyle = TextStyle::new(15.0, 650.0);
