use std::sync::Arc;
use std::time::Duration;

use discidium_model::traffic::{Tap, Traffic};
use discidium_net::Transport;
use discidium_net::client as wreq;
use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use tokio::time::{Instant, sleep};
use tracing::debug;
use wreq::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap};
use wreq::multipart::{Form, Part};

use crate::Endpoint;
use crate::endpoint::{Method, route_key};
use crate::ratelimit::{Limiter, seconds};

#[derive(Clone)]
pub enum Auth {
    User(String),
    Bot(String),
}

impl Auth {
    fn header(&self) -> String {
        match self {
            Self::User(token) => token.clone(),
            Self::Bot(token) => format!("Bot {token}"),
        }
    }
}

#[derive(Clone)]
pub struct Config {
    pub base_url: String,
    pub auth: Auth,
    pub transport: Transport,
    pub headers: Vec<(&'static str, String)>,
    pub tap: Option<Arc<dyn Tap>>,
    pub max_retries: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("request failed: {0}")]
    Transport(#[from] wreq::Error),
    #[error("Discord returned {status}: {message}")]
    Api {
        status: u16,
        code: Option<u64>,
        message: String,
    },
    #[error(
        "Discord wants you to solve a CAPTCHA first. Do this once in the official Discord app, then try again here"
    )]
    Captcha,
    #[error("still rate limited after retrying, retry after {retry_after:?}")]
    RateLimited { retry_after: Duration },
    #[error("could not decode the response: {0}")]
    Decode(#[from] serde_json::Error),
    #[error("Discord's web app page has no build number")]
    NoBuildNumber,
}

#[derive(Clone, Debug)]
pub struct Response {
    pub status: u16,
    pub body: String,
}

impl Response {
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, Error> {
        Ok(serde_json::from_str(&self.body)?)
    }
}

#[derive(Deserialize)]
struct ApiError {
    #[serde(default)]
    captcha_key: Option<IgnoredAny>,
    #[serde(default)]
    code: Option<u64>,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Deserialize)]
struct RateLimitBody {
    retry_after: f64,
    #[serde(default)]
    global: bool,
}

pub struct Client {
    config: Config,
    limiter: Limiter,
}

impl Client {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            limiter: Limiter::default(),
        }
    }

    pub const fn auth(&self) -> &Auth {
        &self.config.auth
    }

    #[expect(
        clippy::significant_drop_tightening,
        reason = "the bucket stays locked for the whole request so requests on one route go out one at a time"
    )]
    pub async fn execute(&self, endpoint: &Endpoint) -> Result<Response, Error> {
        let method = endpoint.method();
        let path = endpoint.path();
        let body = endpoint.body()?;
        let bucket = self.limiter.bucket(route_key(method, &path));
        let mut bucket = bucket.lock().await;
        let mut attempt = 0;
        loop {
            if let Some(wait) = self.limiter.global_wait(Instant::now()) {
                sleep(wait).await;
            }
            if let Some(wait) = bucket.wait_time(Instant::now()) {
                debug!(?wait, %path, "waiting for the rate limit bucket");
                sleep(wait).await;
            }
            let response = self
                .send(method, &path, body.as_deref(), multipart(endpoint)?)
                .await?;
            let status = response.status().as_u16();
            let headers = response.headers().clone();
            bucket.update(
                header_u64(&headers, "x-ratelimit-remaining"),
                header_f64(&headers, "x-ratelimit-reset-after").and_then(seconds),
                Instant::now(),
            );
            let text = response.text().await?;
            if let Some(tap) = &self.config.tap {
                tap.record(Traffic::Http {
                    method: method.as_str(),
                    path: &path,
                    request_body: body.as_deref(),
                    status,
                    response_body: &text,
                });
            }
            if status == 429 {
                let limit: Option<RateLimitBody> = serde_json::from_str(&text).ok();
                let retry_after = limit
                    .as_ref()
                    .and_then(|limit| seconds(limit.retry_after))
                    .or_else(|| header_f64(&headers, "retry-after").and_then(seconds))
                    .unwrap_or(Duration::from_secs(1));
                let global = limit.is_some_and(|limit| limit.global)
                    || headers.contains_key("x-ratelimit-global");
                if global {
                    self.limiter.block_globally(Instant::now() + retry_after);
                }
                if attempt >= self.config.max_retries {
                    return Err(Error::RateLimited { retry_after });
                }
                attempt += 1;
                sleep(retry_after).await;
                continue;
            }
            if (200..300).contains(&status) {
                return Ok(Response { status, body: text });
            }
            let api: Option<ApiError> = serde_json::from_str(&text).ok();
            if status == 400 && api.as_ref().is_some_and(|api| api.captcha_key.is_some()) {
                return Err(Error::Captcha);
            }
            return Err(Error::Api {
                status,
                code: api.as_ref().and_then(|api| api.code),
                message: api
                    .and_then(|api| api.message)
                    .unwrap_or_else(|| text.chars().take(200).collect()),
            });
        }
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<&str>,
        form: Option<Form>,
    ) -> Result<wreq::Response, Error> {
        let method = match method {
            Method::Get => wreq::Method::GET,
            Method::Post => wreq::Method::POST,
            Method::Patch => wreq::Method::PATCH,
            Method::Put => wreq::Method::PUT,
            Method::Delete => wreq::Method::DELETE,
        };
        let url = format!("{}{path}", self.config.base_url.trim_end_matches('/'));
        let mut request = self
            .config
            .transport
            .api(method, &url)
            .header(AUTHORIZATION, self.config.auth.header());
        for (name, value) in &self.config.headers {
            request = request.header(*name, value);
        }
        if let Some(body) = body {
            request = request
                .header(CONTENT_TYPE, "application/json")
                .body(body.to_owned());
        }
        if let Some(form) = form {
            request = request.multipart(form);
        }
        Ok(request.send().await?)
    }
}

fn multipart(endpoint: &Endpoint) -> Result<Option<Form>, Error> {
    let Endpoint::UploadMessage { message, files, .. } = endpoint else {
        return Ok(None);
    };
    let mut payload = serde_json::to_value(message)?;
    let attachments: Vec<serde_json::Value> = files
        .iter()
        .enumerate()
        .map(|(index, file)| serde_json::json!({"id": index, "filename": file.name}))
        .collect();
    if let Some(object) = payload.as_object_mut() {
        object.insert("attachments".to_owned(), attachments.into());
    }
    let mut form = Form::new().text("payload_json", payload.to_string());
    for (index, file) in files.iter().enumerate() {
        form = form.part(
            format!("files[{index}]"),
            Part::bytes(file.bytes.clone()).file_name(file.name.clone()),
        );
    }
    Ok(Some(form))
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

fn header_u64(headers: &HeaderMap, name: &str) -> Option<u64> {
    header_str(headers, name)?.parse().ok()
}

fn header_f64(headers: &HeaderMap, name: &str) -> Option<f64> {
    header_str(headers, name)?.parse().ok()
}

#[cfg(test)]
mod tests;
