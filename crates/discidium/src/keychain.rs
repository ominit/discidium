use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};

use discidium_core::{Account, AccountKind};
use rune::credentials::Credentials;
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::state::accounts::SavedAccount;
use crate::state::{Inbox, Wake};

const SERVICE: &str = "discidium";
const LIST: &str = "accounts";

#[derive(Serialize, Deserialize)]
struct Saved {
    bot: bool,
    token: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    picture: Option<String>,
}

const fn kind(bot: bool) -> AccountKind {
    if bot {
        AccountKind::Bot
    } else {
        AccountKind::User
    }
}

pub fn decode(label: &str, secret: &[u8]) -> Vec<SavedAccount> {
    if label == LIST {
        return serde_json::from_slice::<Vec<Saved>>(secret)
            .unwrap_or_default()
            .into_iter()
            .map(|saved| SavedAccount {
                account: Account {
                    kind: kind(saved.bot),
                    token: saved.token,
                },
                name: saved.name,
                picture: saved.picture,
            })
            .collect();
    }
    String::from_utf8(secret.to_vec())
        .ok()
        .map(|token| SavedAccount {
            account: Account {
                kind: kind(label == "bot"),
                token,
            },
            name: None,
            picture: None,
        })
        .into_iter()
        .collect()
}

pub fn encode(accounts: Vec<SavedAccount>) -> Vec<u8> {
    let saved: Vec<Saved> = accounts
        .into_iter()
        .map(|saved| Saved {
            bot: saved.account.kind == AccountKind::Bot,
            token: saved.account.token,
            name: saved.name,
            picture: saved.picture,
        })
        .collect();
    serde_json::to_vec(&saved).unwrap_or_default()
}

pub fn load(inbox: Sender<Inbox>, wake: Wake) {
    std::thread::spawn(move || {
        let accounts = match Credentials::system().read(SERVICE) {
            Ok(Some(credential)) => Some(decode(credential.account(), credential.secret())),
            Ok(None) => Some(Vec::new()),
            Err(error) => {
                warn!(%error, "could not read the saved tokens");
                None
            }
        };
        if inbox.send(Inbox::StoredAccounts(accounts)).is_ok() {
            wake();
        }
    });
}

pub fn save(accounts: Vec<SavedAccount>) {
    static WRITER: OnceLock<Sender<Vec<SavedAccount>>> = OnceLock::new();
    let writer = WRITER.get_or_init(|| {
        let (sender, receiver) = channel::<Vec<SavedAccount>>();
        std::thread::spawn(move || {
            for accounts in receiver {
                let result = if accounts.is_empty() {
                    Credentials::system().delete(SERVICE).map(|_removed| ())
                } else {
                    Credentials::system().write(SERVICE, LIST, &encode(accounts))
                };
                if let Err(error) = result {
                    warn!(%error, "could not save the tokens");
                }
            }
        });
        sender
    });
    if writer.send(accounts).is_err() {
        warn!("the token writer stopped");
    }
}

#[cfg(test)]
mod tests;
