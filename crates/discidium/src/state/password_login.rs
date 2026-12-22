use std::sync::Arc;

use discidium_core::http::{Error, LoginReply, MfaMethod, SecondFactor};
use discidium_core::{AccountKind, Login, LoginError};
use rune::{TextEdit, Tx};
use tokio::task::AbortHandle;

use super::code_login::next_attempt;
use super::{Inbox, LoginForm, State};
use crate::captcha;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignIn {
    Password,
    Token,
}

pub enum PasswordUpdate {
    Replied(LoginReply),
    Texted(String),
    Failed(String),
}

pub struct SecondStep {
    pub factor: SecondFactor,
    pub method: MfaMethod,
    pub code: TextEdit,
    pub phone: Option<String>,
}

pub struct CaptchaPage {
    pub url: String,
    attempt: u64,
    opened: bool,
}

pub struct Attempt {
    id: u64,
    task: Option<AbortHandle>,
}

impl Drop for Attempt {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

impl State {
    pub(super) fn login_api(&self, attempt: u64) -> Option<Login> {
        let form = self.login_form()?;
        let inbox = self.inbox_tx.clone();
        let wake = Arc::clone(&self.backend.wake);
        Some(Login {
            app: self.backend.web_app.clone()?,
            transport: self.transport.clone()?,
            properties: self.properties.clone(),
            liveness: Arc::clone(&self.liveness),
            fingerprint: Arc::clone(&form.fingerprint),
            solve_captcha: Arc::new(move |challenge| {
                let inbox = inbox.clone();
                let wake = Arc::clone(&wake);
                Box::pin(captcha::solve(challenge, move |url| {
                    if inbox.send(Inbox::Captcha { attempt, url }).is_ok() {
                        wake();
                    }
                }))
            }),
        })
    }

    pub fn can_use_password(&self) -> bool {
        self.backend.web_app.is_some() && self.transport.is_some()
    }

    pub fn login_field(&mut self) -> &mut TextEdit {
        match self.screen.login_form_mut() {
            Some(form) => &mut form.login,
            None => &mut self.scratch,
        }
    }

    pub fn password_field(&mut self) -> &mut TextEdit {
        match self.screen.login_form_mut() {
            Some(form) => &mut form.password,
            None => &mut self.scratch,
        }
    }

    pub fn second_code_field(&mut self) -> &mut TextEdit {
        match self
            .screen
            .login_form_mut()
            .and_then(|form| form.second.as_mut())
        {
            Some(second) => &mut second.code,
            None => &mut self.scratch,
        }
    }

    pub fn use_sign_in(&mut self, method: SignIn) {
        if let Some(form) = self.login_form_mut() {
            form.stop();
            form.method = method;
            form.error = None;
            form.token.focused = method == SignIn::Token;
            form.login.focused = method == SignIn::Password;
            form.password.focused = false;
        }
    }

    pub fn use_second_factor(&mut self, method: MfaMethod) {
        if let Some(form) = self.login_form_mut()
            && let Some(second) = &mut form.second
        {
            second.method = method;
            second.code = focused(TextEdit::new(""));
            form.error = None;
        }
    }

    pub fn leave_second_step(&mut self) {
        if let Some(form) = self.login_form_mut() {
            form.stop();
            form.second = None;
            form.error = None;
            form.password.focused = true;
        }
    }

    pub(super) fn submit_password(&mut self) {
        let Some(form) = self.login_form_mut() else {
            return;
        };
        let login = login_name(&form.login.text);
        let password = form.password.text.clone();
        if login.is_empty() || password.is_empty() {
            form.error = Some("Enter your email and password first.".to_owned());
            return;
        }
        self.attempt(async move |api| {
            api.password(&login, &password)
                .await
                .map(PasswordUpdate::Replied)
        });
    }

    pub(super) fn submit_second_factor(&mut self) {
        let Some(form) = self.login_form_mut() else {
            return;
        };
        let Some(second) = &form.second else {
            return;
        };
        let method = second.method;
        let factor = second.factor.clone();
        let code: String = second
            .code
            .text
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect();
        if code.is_empty() {
            form.error = Some("Enter the code first.".to_owned());
            return;
        }
        self.attempt(async move |api| {
            api.verify(&factor, method, &code)
                .await
                .map(|token| PasswordUpdate::Replied(LoginReply::Token(token)))
        });
    }

    pub fn text_login_code(&mut self) {
        let Some(factor) = self
            .login_form()
            .and_then(|form| form.second.as_ref())
            .map(|second| second.factor.clone())
        else {
            return;
        };
        self.attempt(async move |api| api.text_code(&factor).await.map(PasswordUpdate::Texted));
    }

    fn attempt<F>(&mut self, run: impl FnOnce(Login) -> F + Send + 'static)
    where
        F: Future<Output = Result<PasswordUpdate, LoginError>> + Send + 'static,
    {
        if self.login_form().is_none_or(LoginForm::busy) {
            return;
        }
        let id = next_attempt();
        let task = if self.awaiting_properties.is_some() {
            None
        } else {
            let Some(api) = self.login_api(id) else {
                return;
            };
            let inbox = self.inbox_tx.clone();
            let wake = Arc::clone(&self.backend.wake);
            let task = self.backend.runtime.spawn(async move {
                let update = run(api)
                    .await
                    .unwrap_or_else(|error| PasswordUpdate::Failed(explain(&error)));
                let update = Inbox::PasswordLogin {
                    attempt: id,
                    update,
                };
                if inbox.send(update).is_ok() {
                    wake();
                }
            });
            Some(task.abort_handle())
        };
        if let Some(form) = self.login_form_mut() {
            form.error = None;
            form.attempt = Some(Attempt { id, task });
        }
    }

    pub(super) fn resume_password(&mut self) {
        let waiting = self
            .login_form_mut()
            .and_then(|form| form.attempt.take_if(|attempt| attempt.task.is_none()));
        if waiting.is_some() {
            self.submit_password();
        }
    }

    pub(super) fn password_update(&mut self, attempt: u64, update: PasswordUpdate) {
        let Some(form) = self
            .login_form_mut()
            .filter(|form| form.attempt.as_ref().is_some_and(|at| at.id == attempt))
        else {
            return;
        };
        form.stop();
        match update {
            PasswordUpdate::Replied(LoginReply::Token(token)) => {
                self.sign_in(AccountKind::User, token);
            }
            PasswordUpdate::Replied(LoginReply::SecondFactor(factor)) => {
                let Some(method) = factor.methods.first().copied() else {
                    form.error = Some(
                        "This account only accepts a security key, which Discidium can't use yet. Scan the code with your phone instead."
                            .to_owned(),
                    );
                    return;
                };
                form.login.focused = false;
                form.password.focused = false;
                form.second = Some(SecondStep {
                    factor,
                    method,
                    code: focused(TextEdit::new("")),
                    phone: None,
                });
            }
            PasswordUpdate::Texted(phone) => {
                if let Some(second) = &mut form.second {
                    second.phone = Some(phone);
                    second.code.focused = true;
                }
            }
            PasswordUpdate::Failed(reason) => form.error = Some(reason),
        }
    }

    pub(super) fn captcha_ready(&mut self, attempt: u64, url: String) {
        if let Some(form) = self.login_form_mut()
            && form.expects(attempt)
        {
            form.captcha = Some(CaptchaPage {
                url,
                attempt,
                opened: false,
            });
        }
    }

    pub(super) fn open_captcha(&mut self, tx: &mut Tx) {
        if let Some(form) = self.login_form_mut()
            && let Some(page) = &mut form.captcha
            && !page.opened
        {
            page.opened = true;
            if let Err(error) = tx.open_url(&page.url) {
                form.error = Some(format!("Couldn't open your browser: {error}."));
            }
        }
    }

    pub fn reopen_captcha(&mut self) {
        if let Some(page) = self.login_form_mut().and_then(|form| form.captcha.as_mut()) {
            page.opened = false;
        }
    }

    pub fn cancel_captcha(&mut self) {
        let Some(form) = self.login_form_mut() else {
            return;
        };
        let for_code = form.attempt.is_none();
        form.stop();
        if for_code {
            self.request_code();
        }
    }
}

impl LoginForm {
    pub const fn busy(&self) -> bool {
        self.attempt.is_some()
    }

    pub(super) fn stop(&mut self) {
        self.attempt = None;
        self.captcha = None;
    }

    pub(super) fn finish_captcha(&mut self, attempt: u64) {
        self.captcha.take_if(|page| page.attempt == attempt);
    }

    fn expects(&self, attempt: u64) -> bool {
        self.attempt.as_ref().is_some_and(|at| at.id == attempt)
            || self
                .code
                .as_ref()
                .is_some_and(|code| code.attempt() == attempt)
    }
}

pub(super) const fn focused(mut edit: TextEdit) -> TextEdit {
    edit.focused = true;
    edit
}

fn login_name(typed: &str) -> String {
    let typed = typed.trim();
    if typed.starts_with('+') {
        typed
            .chars()
            .filter(|letter| letter.is_ascii_digit() || *letter == '+')
            .collect()
    } else {
        typed.to_owned()
    }
}

const ACCOUNT_BEING_DELETED: u64 = 20_011;
const ACCOUNT_DISABLED: u64 = 20_013;
const PHONE_CHECK_NEEDED: u64 = 70_007;

fn explain(error: &LoginError) -> String {
    match error {
        LoginError::Http(Error::Api { code, message, .. }) => match *code {
            Some(ACCOUNT_BEING_DELETED | ACCOUNT_DISABLED) => {
                "This account is turned off. Log in on discord.com to turn it back on.".to_owned()
            }
            Some(PHONE_CHECK_NEEDED) => {
                "Discord wants to check this new location by phone. Log in with your email instead."
                    .to_owned()
            }
            Some(_) | None => message.clone(),
        },
        LoginError::Http(Error::Captcha(_)) => {
            "Discord didn't accept the CAPTCHA. Wait a while, then try again.".to_owned()
        }
        LoginError::Http(_)
        | LoginError::Expired
        | LoginError::Cancelled
        | LoginError::CaptchaUnavailable(_)
        | LoginError::CaptchaTimedOut
        | LoginError::WebSocket(_)
        | LoginError::Protocol(_) => format!("Couldn't log in: {error}."),
    }
}

#[cfg(test)]
mod tests;
