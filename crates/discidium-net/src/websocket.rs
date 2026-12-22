use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::Role;
use wreq::header::{
    CACHE_CONTROL, CONNECTION, ORIGIN, PRAGMA, SEC_WEBSOCKET_ACCEPT, SEC_WEBSOCKET_KEY,
    SEC_WEBSOCKET_VERSION, UPGRADE,
};
use wreq::{StatusCode, Upgraded};

use crate::Transport;
use crate::transport::ORIGIN_URL;

pub type WebSocket = WebSocketStream<Upgraded>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Transport(#[from] wreq::Error),
    #[error("{0} is not a WebSocket address")]
    Address(String),
    #[error("the server answered {0} instead of opening a WebSocket")]
    Refused(StatusCode),
    #[error("the server sent the wrong WebSocket key back")]
    WrongKey,
}

impl Transport {
    pub async fn websocket(&self, url: &str) -> Result<WebSocket, Error> {
        let rest = url
            .strip_prefix("ws")
            .filter(|rest| rest.starts_with("://") || rest.starts_with("s://"))
            .ok_or_else(|| Error::Address(url.to_owned()))?;
        let key = generate_key();
        let mut request = self
            .websocket_client()
            .get(format!("http{rest}"))
            .header(CONNECTION, "Upgrade")
            .header(UPGRADE, "websocket")
            .header(SEC_WEBSOCKET_VERSION, "13")
            .header(SEC_WEBSOCKET_KEY, &key);
        if self.is_browser() {
            request = request
                .header(PRAGMA, "no-cache")
                .header(CACHE_CONTROL, "no-cache")
                .header(ORIGIN, ORIGIN_URL);
        }
        let response = request.send().await?;
        if response.status() != StatusCode::SWITCHING_PROTOCOLS {
            return Err(Error::Refused(response.status()));
        }
        if response
            .headers()
            .get(SEC_WEBSOCKET_ACCEPT)
            .is_none_or(|accept| accept.as_bytes() != derive_accept_key(key.as_bytes()).as_bytes())
        {
            return Err(Error::WrongKey);
        }
        let upgraded = response.upgrade().await?;
        Ok(WebSocketStream::from_raw_socket(upgraded, Role::Client, None).await)
    }
}

#[cfg(test)]
mod tests;
