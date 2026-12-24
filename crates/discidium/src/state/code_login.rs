use std::sync::atomic::{AtomicU64, Ordering};

use discidium_core::{AccountKind, LoginError, RemoteAuthStep};
use qrcodegen::{QrCode, QrCodeEcc};
use tokio::task::AbortHandle;

use super::{Inbox, LoginForm, Screen, SignIn, State};

static NEXT_ATTEMPT: AtomicU64 = AtomicU64::new(1);

pub(super) fn next_attempt() -> u64 {
    NEXT_ATTEMPT.fetch_add(1, Ordering::Relaxed)
}

pub enum CodeUpdate {
    Step(RemoteAuthStep),
    Token(String),
    Stopped(String),
}

pub enum CodeStage {
    Loading,
    Ready(QrCode),
    Scanned { username: String },
    Stopped(String),
}

pub struct CodeLogin {
    pub stage: CodeStage,
    attempt: u64,
    task: Option<AbortHandle>,
}

impl Drop for CodeLogin {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

impl CodeLogin {
    pub const fn attempt(&self) -> u64 {
        self.attempt
    }
}

impl State {
    pub(super) fn show_login(&mut self, error: Option<String>) {
        let method = if self.can_use_password() {
            SignIn::Password
        } else {
            SignIn::Token
        };
        let mut form = LoginForm::new(method, error);
        form.adding = self.has_other_accounts();
        self.screen = Screen::Login(Box::new(form));
        self.request_code();
    }

    pub fn request_code(&mut self) {
        let attempt = next_attempt();
        let Some(login) = self.login_api(attempt) else {
            return;
        };
        let task = self.awaiting_properties.is_none().then(|| {
            let inbox = self.inbox_tx.clone();
            let wake = std::sync::Arc::clone(&self.backend.wake);
            let task = self.backend.runtime.spawn(async move {
                let report = |update| {
                    if inbox.send(Inbox::CodeLogin { attempt, update }).is_ok() {
                        wake();
                    }
                };
                let update = match login.scan(|step| report(CodeUpdate::Step(step))).await {
                    Ok(token) => CodeUpdate::Token(token),
                    Err(error) => CodeUpdate::Stopped(explain(&error)),
                };
                report(update);
            });
            task.abort_handle()
        });
        if let Some(form) = self.login_form_mut() {
            form.code = Some(CodeLogin {
                stage: CodeStage::Loading,
                attempt,
                task,
            });
        }
    }

    pub(super) fn code_update(&mut self, attempt: u64, update: CodeUpdate) {
        if let Some(form) = self.login_form_mut() {
            form.finish_captcha(attempt);
        }
        let Some(code) = self
            .login_form_mut()
            .and_then(|form| form.code.as_mut())
            .filter(|code| code.attempt == attempt)
        else {
            return;
        };
        match update {
            CodeUpdate::Step(RemoteAuthStep::Code(url)) => {
                code.stage = match QrCode::encode_text(&url, QrCodeEcc::Low) {
                    Ok(qr) => CodeStage::Ready(qr),
                    Err(error) => CodeStage::Stopped(error.to_string()),
                };
            }
            CodeUpdate::Step(RemoteAuthStep::Scanned { username }) => {
                code.stage = CodeStage::Scanned { username };
            }
            CodeUpdate::Stopped(reason) => code.stage = CodeStage::Stopped(reason),
            CodeUpdate::Token(token) => self.sign_in(AccountKind::User, token),
        }
    }
}

fn explain(error: &LoginError) -> String {
    match error {
        LoginError::Expired => "This code expired.".to_owned(),
        LoginError::Cancelled => "You cancelled the login on your phone.".to_owned(),
        LoginError::Http(_)
        | LoginError::CaptchaUnavailable(_)
        | LoginError::CaptchaTimedOut
        | LoginError::WebSocket(_)
        | LoginError::Protocol(_) => format!("Couldn't log in with a code: {error}."),
    }
}
