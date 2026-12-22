use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use discidium_http::WebApp;
use discidium_net::{Transport, WebSocket, WebSocketError};
use futures_util::{SinkExt, StreamExt};
use getrandom::SysRng;
use getrandom::rand_core::UnwrapErr;
use rsa::pkcs8::EncodePublicKey;
use rsa::{Oaep, PrivateKey};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::time::{Instant, sleep_until, timeout_at};
use tokio_tungstenite::tungstenite::Message;
use tracing::debug;

use crate::{AccountKind, ClientProperties, Liveness};

const KEY_BITS: usize = 2048;
const PATIENCE: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub struct RemoteAuth {
    pub app: WebApp,
    pub transport: Transport,
    pub properties: ClientProperties,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteAuthStep {
    Code(String),
    Scanned { username: String },
}

#[derive(Debug, thiserror::Error)]
pub enum RemoteAuthError {
    #[error("the code expired")]
    Expired,
    #[error("the login was cancelled on your phone")]
    Cancelled,
    #[error(transparent)]
    Http(#[from] discidium_http::Error),
    #[error(transparent)]
    WebSocket(#[from] WebSocketError),
    #[error("Discord sent something unexpected during the login: {0}")]
    Protocol(String),
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Received {
    Hello {
        heartbeat_interval: u64,
        timeout_ms: u64,
    },
    NonceProof {
        encrypted_nonce: String,
    },
    PendingRemoteInit {
        fingerprint: String,
    },
    PendingTicket {
        encrypted_user_payload: String,
    },
    PendingLogin {
        ticket: String,
    },
    HeartbeatAck,
    Cancel,
    #[serde(other)]
    Unknown,
}

struct Key {
    private: PrivateKey,
    public: Vec<u8>,
}

impl Key {
    fn generate() -> Result<Self, RemoteAuthError> {
        let private = PrivateKey::new(&mut UnwrapErr(SysRng), KEY_BITS).map_err(protocol)?;
        let public = private
            .to_public_key()
            .to_public_key_der()
            .map_err(protocol)?
            .into_vec();
        Ok(Self { private, public })
    }

    fn fingerprint(&self) -> String {
        URL_SAFE_NO_PAD.encode(Sha256::digest(&self.public))
    }

    fn decrypt(&self, encoded: &str) -> Result<Vec<u8>, RemoteAuthError> {
        let bytes = STANDARD.decode(encoded).map_err(protocol)?;
        self.private
            .decrypt(Oaep::<Sha256>::new(), &bytes)
            .map_err(protocol)
    }

    fn decrypt_text(&self, encoded: &str) -> Result<String, RemoteAuthError> {
        String::from_utf8(self.decrypt(encoded)?).map_err(protocol)
    }
}

fn protocol(error: impl std::fmt::Display) -> RemoteAuthError {
    RemoteAuthError::Protocol(error.to_string())
}

impl RemoteAuth {
    pub async fn token(&self, step: impl Fn(RemoteAuthStep)) -> Result<String, RemoteAuthError> {
        let headers = || {
            self.properties
                .headers(AccountKind::User, &Liveness::default())
                .map_err(discidium_http::Error::from)
        };
        let fingerprint = match self.app.experiments(&self.transport, headers()?).await {
            Ok(experiments) => experiments.fingerprint,
            Err(error) => {
                debug!(%error, "logging in without a fingerprint");
                None
            }
        };
        let key = tokio::task::spawn_blocking(Key::generate)
            .await
            .map_err(protocol)??;
        let mut socket = self.transport.websocket(&self.app.remote_auth).await?;
        let ticket = wait_for_ticket(&mut socket, &key, step).await?;
        let mut headers = headers()?;
        if let Some(fingerprint) = fingerprint {
            headers.push(("x-fingerprint", fingerprint));
        }
        let encrypted = self
            .app
            .exchange_ticket(&self.transport, headers, &ticket)
            .await?;
        key.decrypt_text(&encrypted)
    }
}

async fn wait_for_ticket(
    socket: &mut WebSocket,
    key: &Key,
    step: impl Fn(RemoteAuthStep),
) -> Result<String, RemoteAuthError> {
    let mut deadline = Instant::now() + PATIENCE;
    let mut interval = PATIENCE;
    let mut next_heartbeat = None;
    let mut acked = true;
    loop {
        let message = tokio::select! {
            message = timeout_at(deadline, receive(socket)) => {
                message.map_err(|_elapsed| RemoteAuthError::Expired)??
            }
            () = sleep_until(next_heartbeat.unwrap_or(deadline)), if next_heartbeat.is_some() => {
                if !acked {
                    return Err(protocol("the connection stopped answering"));
                }
                acked = false;
                next_heartbeat = Some(Instant::now() + interval);
                send(socket, &json!({"op": "heartbeat"})).await?;
                continue;
            }
        };
        match message {
            Received::Hello {
                heartbeat_interval,
                timeout_ms,
            } => {
                interval = Duration::from_millis(heartbeat_interval.max(1000));
                next_heartbeat = Some(Instant::now() + interval);
                deadline = Instant::now() + Duration::from_millis(timeout_ms) + PATIENCE;
                let public = STANDARD.encode(&key.public);
                send(socket, &json!({"op": "init", "encoded_public_key": public})).await?;
            }
            Received::NonceProof { encrypted_nonce } => {
                let nonce = URL_SAFE_NO_PAD.encode(key.decrypt(&encrypted_nonce)?);
                send(socket, &json!({"op": "nonce_proof", "nonce": nonce})).await?;
            }
            Received::PendingRemoteInit { fingerprint } => {
                if fingerprint != key.fingerprint() {
                    return Err(protocol("the login code does not belong to this device"));
                }
                step(RemoteAuthStep::Code(format!(
                    "https://discord.com/ra/{fingerprint}"
                )));
            }
            Received::PendingTicket {
                encrypted_user_payload,
            } => {
                let user = key.decrypt_text(&encrypted_user_payload)?;
                let username = user.splitn(4, ':').nth(3).unwrap_or_default().to_owned();
                step(RemoteAuthStep::Scanned { username });
            }
            Received::PendingLogin { ticket } => return Ok(ticket),
            Received::Cancel => return Err(RemoteAuthError::Cancelled),
            Received::HeartbeatAck => acked = true,
            Received::Unknown => debug!("ignoring an unknown login message"),
        }
    }
}

async fn receive(socket: &mut WebSocket) -> Result<Received, RemoteAuthError> {
    loop {
        match socket.next().await {
            Some(Ok(Message::Text(text))) => {
                return serde_json::from_str(&text).map_err(protocol);
            }
            Some(Ok(Message::Close(Some(frame)))) if u16::from(frame.code) != 4003 => {
                return Err(protocol(format!("closed with {}", frame.code)));
            }
            Some(Ok(Message::Close(_))) | None => return Err(RemoteAuthError::Expired),
            Some(Ok(
                Message::Binary(_) | Message::Ping(_) | Message::Pong(_) | Message::Frame(_),
            )) => {}
            Some(Err(error)) => return Err(protocol(error)),
        }
    }
}

async fn send(socket: &mut WebSocket, value: &Value) -> Result<(), RemoteAuthError> {
    socket
        .send(Message::text(value.to_string()))
        .await
        .map_err(protocol)
}

#[cfg(test)]
mod tests;
