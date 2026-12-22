use discidium_net::Transport;
use discidium_net::client::header::CONTENT_TYPE;
use discidium_net::client::{Method, RequestBuilder};
use serde::Deserialize;
use serde_json::json;

use crate::Error;
use crate::client::failure;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebApp {
    pub page: String,
    pub api: String,
    pub remote_auth: String,
}

impl Default for WebApp {
    fn default() -> Self {
        Self {
            page: "https://discord.com/login".to_owned(),
            api: "https://discord.com/api/v9".to_owned(),
            remote_auth: "wss://remote-auth-gateway.discord.gg/?v=2".to_owned(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Experiments {
    #[serde(default)]
    pub installation: Option<String>,
    #[serde(default)]
    pub fingerprint: Option<String>,
}

#[derive(Deserialize)]
struct Exchanged {
    encrypted_token: String,
}

impl WebApp {
    pub async fn build_number(&self, transport: &Transport) -> Result<u64, Error> {
        let html = transport
            .page(&self.page)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        parse(&html).ok_or(Error::NoBuildNumber)
    }

    pub async fn experiments(
        &self,
        transport: &Transport,
        headers: Vec<(&'static str, String)>,
    ) -> Result<Experiments, Error> {
        let url = format!("{}/experiments?with_guild_experiments=true", self.api);
        let request = transport.logged_out_api(Method::GET, &url);
        Ok(serde_json::from_str(&send(request, headers).await?)?)
    }

    pub async fn exchange_ticket(
        &self,
        transport: &Transport,
        headers: Vec<(&'static str, String)>,
        ticket: &str,
    ) -> Result<String, Error> {
        let url = format!("{}/users/@me/remote-auth/login", self.api);
        let request = transport
            .logged_out_api(Method::POST, &url)
            .header(CONTENT_TYPE, "application/json")
            .body(json!({ "ticket": ticket }).to_string());
        let exchanged: Exchanged = serde_json::from_str(&send(request, headers).await?)?;
        Ok(exchanged.encrypted_token)
    }
}

async fn send(
    mut request: RequestBuilder,
    headers: Vec<(&'static str, String)>,
) -> Result<String, Error> {
    for (name, value) in headers {
        request = request.header(name, value);
    }
    let response = request.send().await?;
    let status = response.status().as_u16();
    let text = response.text().await?;
    if (200..300).contains(&status) {
        Ok(text)
    } else {
        Err(failure(status, &text))
    }
}

fn parse(html: &str) -> Option<u64> {
    let (_, rest) = html.split_once(r#""BUILD_NUMBER":""#)?;
    rest.split_once('"')?.0.parse().ok()
}

#[cfg(test)]
mod tests;
