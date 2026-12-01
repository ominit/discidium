#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AccountKind {
    User,
    Bot,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Account {
    pub kind: AccountKind,
    pub token: String,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("kind", &self.kind)
            .field("token", &"<redacted>")
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capabilities {
    pub server_read_state: bool,
    pub relationships: bool,
    pub search: bool,
    pub join_by_invite: bool,
}

impl AccountKind {
    pub const fn capabilities(self) -> Capabilities {
        let user = matches!(self, Self::User);
        Capabilities {
            server_read_state: user,
            relationships: user,
            search: user,
            join_by_invite: user,
        }
    }

    pub const fn api_version(self) -> u8 {
        match self {
            Self::User => 9,
            Self::Bot => 10,
        }
    }
}
