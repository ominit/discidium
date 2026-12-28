#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Popover {
    #[default]
    Closed,
    Peeking,
    Open,
}

impl Popover {
    pub fn toggle(&mut self) {
        *self = match self {
            Self::Closed | Self::Peeking => Self::Open,
            Self::Open => Self::Closed,
        };
    }

    pub fn hover(&mut self, inside: bool) {
        if *self != Self::Open {
            *self = if inside { Self::Peeking } else { Self::Closed };
        }
    }
}
