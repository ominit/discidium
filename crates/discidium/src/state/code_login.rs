use std::sync::atomic::{AtomicU64, Ordering};

use discidium_core::{AccountKind, RemoteAuth, RemoteAuthError, RemoteAuthStep};
use qrcodegen::{QrCode, QrCodeEcc};
use tokio::task::AbortHandle;

use super::{Inbox, LoginForm, Screen, State};

static NEXT_ATTEMPT: AtomicU64 = AtomicU64::new(1);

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
    #[cfg(test)]
    pub const fn attempt(&self) -> u64 {
        self.attempt
    }
}

impl State {
    pub(super) fn show_login(&mut self, error: Option<String>) {
        let mut form = LoginForm::new(error);
        form.adding = !self.parked.is_empty();
        self.screen = Screen::Login(Box::new(form));
        self.request_code();
    }

    pub fn request_code(&mut self) {
        let Some(app) = self.backend.web_app.clone() else {
            return;
        };
        let Some(transport) = self.transport.clone() else {
            return;
        };
        if !matches!(self.screen, Screen::Login(_)) {
            return;
        }
        let attempt = NEXT_ATTEMPT.fetch_add(1, Ordering::Relaxed);
        let task = self.awaiting_properties.is_none().then(|| {
            let login = RemoteAuth {
                app,
                transport,
                properties: self.properties.clone(),
            };
            let inbox = self.inbox_tx.clone();
            let wake = std::sync::Arc::clone(&self.backend.wake);
            let task = self.backend.runtime.spawn(async move {
                let report = |update| {
                    if inbox.send(Inbox::CodeLogin { attempt, update }).is_ok() {
                        wake();
                    }
                };
                let update = match login.token(|step| report(CodeUpdate::Step(step))).await {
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

fn explain(error: &RemoteAuthError) -> String {
    match error {
        RemoteAuthError::Expired => "This code expired.".to_owned(),
        RemoteAuthError::Cancelled => "You cancelled the login on your phone.".to_owned(),
        RemoteAuthError::Http(_) | RemoteAuthError::WebSocket(_) | RemoteAuthError::Protocol(_) => {
            format!("Couldn't log in with a code: {error}.")
        }
    }
}
