use std::time::Duration;

use discidium_net::Transport;
use discidium_net::client::header::CONTENT_TYPE;
use discidium_net::client::{Method, RequestBuilder};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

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

#[derive(Clone, Copy)]
pub struct Credentials<'a> {
    pub login: &'a str,
    pub password: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MfaMethod {
    Totp,
    Sms,
    Backup,
}

impl MfaMethod {
    const fn path(self) -> &'static str {
        match self {
            Self::Totp => "totp",
            Self::Sms => "sms",
            Self::Backup => "backup",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct SecondFactor {
    ticket: String,
    instance: Option<String>,
    pub methods: Vec<MfaMethod>,
}

pub enum LoginReply {
    Token(String),
    SecondFactor(SecondFactor),
}

#[derive(Deserialize)]
struct LoggedIn {
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    ticket: Option<String>,
    #[serde(default)]
    login_instance_id: Option<String>,
    #[serde(default)]
    totp: Option<bool>,
    #[serde(default)]
    sms: Option<bool>,
    #[serde(default)]
    backup: Option<bool>,
}

#[derive(Deserialize)]
struct Verified {
    token: String,
}

#[derive(Deserialize)]
struct Texted {
    phone: String,
}

#[derive(Deserialize)]
struct RateLimited {
    retry_after: f64,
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
        let body = json!({ "ticket": ticket });
        let exchanged: Exchanged = self
            .post(transport, "users/@me/remote-auth/login", headers, &body)
            .await?;
        Ok(exchanged.encrypted_token)
    }

    pub async fn login(
        &self,
        transport: &Transport,
        headers: Vec<(&'static str, String)>,
        credentials: Credentials<'_>,
    ) -> Result<LoginReply, Error> {
        let body = json!({
            "login": credentials.login,
            "password": credentials.password,
            "undelete": false,
            "login_source": null,
            "gift_code_sku_id": null,
        });
        let reply: LoggedIn = self.post(transport, "auth/login", headers, &body).await?;
        if let Some(token) = reply.token {
            return Ok(LoginReply::Token(token));
        }
        let Some(ticket) = reply.ticket else {
            return Err(Error::Decode(serde::de::Error::missing_field("ticket")));
        };
        let methods = [
            (MfaMethod::Totp, reply.totp),
            (MfaMethod::Sms, reply.sms),
            (MfaMethod::Backup, reply.backup),
        ]
        .into_iter()
        .filter_map(|(method, offered)| offered.unwrap_or(false).then_some(method))
        .collect();
        Ok(LoginReply::SecondFactor(SecondFactor {
            ticket,
            instance: reply.login_instance_id,
            methods,
        }))
    }

    pub async fn verify_login(
        &self,
        transport: &Transport,
        headers: Vec<(&'static str, String)>,
        factor: &SecondFactor,
        method: MfaMethod,
        code: &str,
    ) -> Result<String, Error> {
        let mut body = json!({
            "code": code,
            "ticket": factor.ticket,
            "login_source": null,
            "gift_code_sku_id": null,
        });
        if let (Some(body), Some(instance)) = (body.as_object_mut(), &factor.instance) {
            body.insert("login_instance_id".to_owned(), json!(instance));
        }
        let path = format!("auth/mfa/{}", method.path());
        let verified: Verified = self.post(transport, &path, headers, &body).await?;
        Ok(verified.token)
    }

    pub async fn text_login_code(
        &self,
        transport: &Transport,
        headers: Vec<(&'static str, String)>,
        factor: &SecondFactor,
    ) -> Result<String, Error> {
        let body = json!({ "ticket": factor.ticket });
        let texted: Texted = self
            .post(transport, "auth/mfa/sms/send", headers, &body)
            .await?;
        Ok(texted.phone)
    }

    async fn post<T: DeserializeOwned>(
        &self,
        transport: &Transport,
        path: &str,
        headers: Vec<(&'static str, String)>,
        body: &Value,
    ) -> Result<T, Error> {
        let request = transport
            .logged_out_api(Method::POST, &format!("{}/{path}", self.api))
            .header(CONTENT_TYPE, "application/json")
            .body(body.to_string());
        Ok(serde_json::from_str(&send(request, headers).await?)?)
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
    } else if status == 429
        && let Ok(limit) = serde_json::from_str::<RateLimited>(&text)
        && let Ok(retry_after) = Duration::try_from_secs_f64(limit.retry_after)
    {
        Err(Error::RateLimited { retry_after })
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
