use std::sync::mpsc::Sender;

use discidium_core::{Account, AccountKind};
use rune::credentials::Credentials;
use tracing::warn;

use crate::state::{Inbox, Wake};

const SERVICE: &str = "discidium";

pub fn load(inbox: Sender<Inbox>, wake: Wake) {
    std::thread::spawn(move || {
        let account = match Credentials::system().read(SERVICE) {
            Ok(Some(credential)) => {
                let kind = match credential.account() {
                    "bot" => AccountKind::Bot,
                    _ => AccountKind::User,
                };
                String::from_utf8(credential.secret().to_vec())
                    .ok()
                    .map(|token| Account { kind, token })
            }
            Ok(None) => None,
            Err(error) => {
                warn!(%error, "could not read the saved token");
                None
            }
        };
        if inbox.send(Inbox::StoredAccount(account)).is_ok() {
            wake();
        }
    });
}

pub fn save(kind: AccountKind, token: String) {
    std::thread::spawn(move || {
        let account = match kind {
            AccountKind::User => "user",
            AccountKind::Bot => "bot",
        };
        if let Err(error) = Credentials::system().write(SERVICE, account, token.as_bytes()) {
            warn!(%error, "could not save the token");
        }
    });
}

pub fn forget() {
    std::thread::spawn(|| {
        if let Err(error) = Credentials::system().delete(SERVICE) {
            warn!(%error, "could not delete the saved token");
        }
    });
}
