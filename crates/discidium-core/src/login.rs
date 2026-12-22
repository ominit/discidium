use std::sync::Arc;

use discidium_http::{Captcha, Credentials, Error, LoginReply, MfaMethod, SecondFactor, WebApp};
use discidium_net::{Transport, WebSocketError};
use futures_util::future::BoxFuture;
use tokio::sync::OnceCell;
use tracing::debug;

use crate::{AccountKind, ClientProperties, Liveness};

const CAPTCHA_ROUNDS: usize = 3;

pub type Fingerprint = Arc<OnceCell<Option<String>>>;
pub type CaptchaSolver =
    Arc<dyn Fn(Captcha) -> BoxFuture<'static, Result<String, LoginError>> + Send + Sync>;

#[derive(Clone)]
pub struct Login {
    pub app: WebApp,
    pub transport: Transport,
    pub properties: ClientProperties,
    pub liveness: Arc<Liveness>,
    pub fingerprint: Fingerprint,
    pub solve_captcha: CaptchaSolver,
}

#[derive(Debug, thiserror::Error)]
pub enum LoginError {
    #[error("the code expired")]
    Expired,
    #[error("the login was cancelled on your phone")]
    Cancelled,
    #[error("couldn't show the CAPTCHA: {0}")]
    CaptchaUnavailable(String),
    #[error("nobody finished the CAPTCHA in time")]
    CaptchaTimedOut,
    #[error(transparent)]
    Http(#[from] Error),
    #[error(transparent)]
    WebSocket(#[from] WebSocketError),
    #[error("Discord sent something unexpected during the login: {0}")]
    Protocol(String),
}

impl Login {
    pub async fn password(&self, login: &str, password: &str) -> Result<LoginReply, LoginError> {
        let credentials = Credentials { login, password };
        self.past_captchas(|headers| self.app.login(&self.transport, headers, credentials))
            .await
    }

    pub async fn verify(
        &self,
        factor: &SecondFactor,
        method: MfaMethod,
        code: &str,
    ) -> Result<String, LoginError> {
        self.past_captchas(|headers| {
            self.app
                .verify_login(&self.transport, headers, factor, method, code)
        })
        .await
    }

    pub async fn text_code(&self, factor: &SecondFactor) -> Result<String, LoginError> {
        self.past_captchas(|headers| self.app.text_login_code(&self.transport, headers, factor))
            .await
    }

    pub(crate) async fn past_captchas<T, F>(
        &self,
        request: impl Fn(Vec<(&'static str, String)>) -> F,
    ) -> Result<T, LoginError>
    where
        F: Future<Output = Result<T, Error>>,
    {
        let mut solved = Vec::new();
        for _ in 0..CAPTCHA_ROUNDS {
            let mut headers = self.headers().await?;
            headers.append(&mut solved);
            match request(headers).await {
                Err(Error::Captcha(captcha)) => {
                    let key = (self.solve_captcha)((*captcha).clone()).await?;
                    solved = captcha.answered(key);
                }
                other => return Ok(other?),
            }
        }
        let mut headers = self.headers().await?;
        headers.append(&mut solved);
        Ok(request(headers).await?)
    }

    async fn headers(&self) -> Result<Vec<(&'static str, String)>, LoginError> {
        let fingerprint = self
            .fingerprint
            .get_or_try_init(|| async {
                match self
                    .app
                    .experiments(&self.transport, self.plain_headers()?)
                    .await
                {
                    Ok(experiments) => Ok::<_, LoginError>(experiments.fingerprint),
                    Err(error) => {
                        debug!(%error, "logging in without a fingerprint");
                        Ok(None)
                    }
                }
            })
            .await?;
        let mut headers = self.plain_headers()?;
        if let Some(fingerprint) = fingerprint {
            headers.push(("x-fingerprint", fingerprint.clone()));
        }
        Ok(headers)
    }

    fn plain_headers(&self) -> Result<Vec<(&'static str, String)>, LoginError> {
        Ok(self
            .properties
            .headers(AccountKind::User, &self.liveness)
            .map_err(Error::from)?)
    }
}

#[cfg(test)]
mod tests;
