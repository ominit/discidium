use rune::Color;
use rune::color::hex;
use rune::tok::{Family, TextStyle};

use discidium_core::model::Status;

pub struct Palette {
    pub rail: Color,
    pub sidebar: Color,
    pub dock: Color,
    pub dock_lit: Color,
    pub dock_hover: Color,
    pub chat: Color,
    pub card: Color,
    pub popover: Color,
    pub chip: Color,
    pub chip_hover: Color,
    pub chip_mine: Color,
    pub cutout: Color,
    pub cutout_lit: Color,
    pub input: Color,
    pub covered: Color,
    pub hover: Color,
    pub selected: Color,
    pub separator: Color,
    pub outline: Color,
    pub scrim: Color,
    pub shadow: Color,
    pub heading: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub link: Color,
    pub mention: Color,
    pub danger: Color,
    pub danger_text: Color,
    pub online: Color,
    pub online_text: Color,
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
            rail: color("#0e0e11"),
            sidebar: color("#17171b"),
            dock: color("#151519"),
            dock_lit: color("#1a1a1f"),
            dock_hover: color("#212125"),
            chat: color("#1c1c21"),
            card: color("#232329"),
            popover: color("#27272e"),
            chip: color("#ffffff12"),
            chip_hover: color("#ffffff1f"),
            chip_mine: color("#2a2d53"),
            cutout: color("#2c2c31"),
            cutout_lit: color("#3d3833"),
            input: color("#26262c"),
            covered: color("#3b3b45"),
            hover: color("#ffffff0d"),
            selected: color("#ffffff1a"),
            separator: color("#ffffff12"),
            outline: color("#ffffff1f"),
            scrim: color("#000000b3"),
            shadow: color("#00000080"),
            heading: color("#f4f4f6"),
            text: color("#dcdce1"),
            muted: color("#a3a4ad"),
            faint: color("#83848e"),
            accent: color("#5865f2"),
            link: color("#6aa8ff"),
            mention: color("#b5c5ff"),
            danger: color("#d83a42"),
            danger_text: color("#f8777d"),
            online: color("#45a366"),
            online_text: color("#7fd39c"),
            idle: color("#ffc04e"),
            dnd: color("#da3e44"),
            offline: color("#83848e"),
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

pub const BODY: TextStyle = TextStyle::new(15.0, 400.0).lh(21.0);
pub const BODY_STRONG: TextStyle = TextStyle::new(15.0, 500.0).lh(21.0);
pub const NAME: TextStyle = TextStyle::new(15.0, 600.0).lh(20.0);
pub const TITLE: TextStyle = TextStyle::new(16.0, 600.0).lh(22.0);
pub const HEADLINE: TextStyle = TextStyle::new(22.0, 700.0).lh(28.0);
pub const PERSON: TextStyle = TextStyle::new(20.0, 700.0).lh(24.0);
pub const DETAIL: TextStyle = TextStyle::new(14.0, 400.0).lh(18.0);
pub const DETAIL_STRONG: TextStyle = TextStyle::new(14.0, 600.0).lh(20.0);
pub const SMALL: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0);
pub const SMALL_STRONG: TextStyle = TextStyle::new(13.0, 500.0).lh(18.0);
pub const ENTRY: TextStyle = TextStyle::new(14.0, 500.0).lh(18.0);
pub const LABEL: TextStyle = TextStyle::new(12.0, 600.0).lh(16.0);
pub const TIME: TextStyle = TextStyle::new(12.0, 400.0).lh(16.0);
pub const TICKING: TextStyle = TIME.features("'tnum' 1");
pub const CHANNEL: TextStyle = TextStyle::new(15.0, 500.0).lh(20.0);
pub const CHANNEL_UNREAD: TextStyle = TextStyle::new(15.0, 600.0).lh(20.0);
pub const BADGE: TextStyle = TextStyle::new(11.0, 700.0).lh(14.0);
pub const CODE: TextStyle = TextStyle {
    family: Family::Mono,
    ..TextStyle::new(13.5, 400.0).lh(20.0)
};
