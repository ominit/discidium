use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use discidium_model::UserId;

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

impl Account {
    pub fn user_id(&self) -> Option<UserId> {
        let part = self.token.split('.').next()?.trim_end_matches('=');
        let bytes = URL_SAFE_NO_PAD.decode(part).ok()?;
        let digits = String::from_utf8(bytes).ok()?;
        digits.parse().ok().map(UserId::new)
    }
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
    pub calls: bool,
    pub video: bool,
}

impl AccountKind {
    pub const fn capabilities(self) -> Capabilities {
        let user = matches!(self, Self::User);
        Capabilities {
            server_read_state: user,
            relationships: user,
            search: user,
            join_by_invite: user,
            calls: user,
            video: user,
        }
    }

    pub const fn api_version(self) -> u8 {
        match self {
            Self::User => 9,
            Self::Bot => 10,
        }
    }
}

#[cfg(test)]
mod tests;
