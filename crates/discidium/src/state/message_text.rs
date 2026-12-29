mod translate;

use tokio::sync::oneshot;

use super::*;

pub use translate::{LANGUAGES, Language, language};

pub struct MessageText {
    id: MessageId,
    pub raw: String,
    pub page: Page,
}

pub enum Page {
    Source,
    Data(String),
    Languages,
}

impl MessageText {
    pub fn shown(&self) -> &str {
        match &self.page {
            Page::Data(data) => data,
            Page::Source | Page::Languages => &self.raw,
        }
    }
}

pub struct Inline {
    raw: String,
    target: Language,
    result: ResultState,
}

enum ResultState {
    Waiting(oneshot::Receiver<translate::Answer>),
    Finished(translate::Answer),
}

#[derive(Clone, Copy, Hash)]
pub enum Line<'a> {
    Waiting,
    Failed(&'static str),
    Translated(&'a translate::Translation, Language),
}

impl Inline {
    pub fn line(&self) -> Line<'_> {
        match &self.result {
            ResultState::Waiting(_) => Line::Waiting,
            ResultState::Finished(Err(problem)) => Line::Failed(problem),
            ResultState::Finished(Ok(answer)) => Line::Translated(answer, self.target),
        }
    }
}

impl ClientScreen {
    fn message_data(&self, id: MessageId) -> Option<String> {
        let message = self
            .session
            .cache()
            .messages(self.channel?)?
            .get(id)?
            .message
            .clone();
        let mut data = serde_json::to_value(message).ok()?;
        discidium_replay::redact(&mut data);
        serde_json::to_string_pretty(&data).ok()
    }

    pub(super) fn check_message_text(&mut self) {
        if !self.translations.is_empty() {
            let Some(channel) = &self.snapshot.channel else {
                self.translations.clear();
                self.message_text = None;
                return;
            };
            self.translations.retain(|id, line| {
                channel
                    .messages
                    .iter()
                    .any(|m| m.id == *id && m.blocked == 0 && m.raw == line.raw)
            });
        }
        if let Some(open) = &self.message_text
            && self
                .message(open.id)
                .is_none_or(|m| m.raw != open.raw || m.blocked != 0)
        {
            self.message_text = None;
        }
    }

    pub(super) fn poll_message_text(&mut self) -> bool {
        let mut changed = false;
        for line in self.translations.values_mut() {
            let ResultState::Waiting(result) = &mut line.result else {
                continue;
            };
            let answer = match result.try_recv() {
                Ok(answer) => answer,
                Err(oneshot::error::TryRecvError::Empty) => continue,
                Err(oneshot::error::TryRecvError::Closed) => Err("Translation stopped."),
            };
            line.result = ResultState::Finished(answer);
            changed = true;
        }
        changed
    }
}

impl State {
    pub fn copy_raw(&self, id: MessageId, tx: &mut Tx) {
        let Some(client) = self.client() else { return };
        let Some(message) = client.message(id) else {
            return;
        };
        if !message.raw.is_empty() {
            tx.copy(message.raw.clone());
        } else if let Some(data) = client.message_data(id) {
            tx.copy(data);
        }
    }

    pub fn show_message_text(&mut self, id: MessageId, page: Page) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(message) = client.message(id) else {
            return;
        };
        let raw = message.raw.clone();
        let page = if raw.is_empty() {
            let Some(data) = client.message_data(id) else {
                return;
            };
            Page::Data(data)
        } else {
            page
        };
        client.menu = None;
        client.message_text = Some(MessageText { id, raw, page });
    }

    pub fn show_message_data(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if let Some(open) = &client.message_text
            && let Some(data) = client.message_data(open.id)
            && let Some(target) = &mut client.message_text
        {
            target.page = Page::Data(data);
        }
    }

    pub fn text_page(&mut self, page: Page) {
        if let Some(open) = self
            .client_mut()
            .and_then(|client| client.message_text.as_mut())
        {
            open.page = page;
        }
    }

    pub fn close_message_text(&mut self) {
        if let Some(client) = self.client_mut() {
            client.message_text = None;
        }
    }

    pub fn pick_language(&mut self, target: Language) {
        if let Some(client) = self.client_mut()
            && let Some(open) = client.message_text.take()
        {
            client.translate_to = target;
            self.translate_message(open.id);
        }
    }

    pub fn dismiss_translation(&mut self, id: MessageId) {
        if let Some(client) = self.client_mut() {
            client.translations.remove(&id);
        }
    }

    pub fn translate_message(&mut self, id: MessageId) {
        let Some(client) = self.client() else { return };
        let Some(message) = client.message(id) else {
            return;
        };
        if message.blocked > 0 || message.formatted.text.is_empty() {
            return;
        }
        let target = client.translate_to;
        if let Some(line) = client.translations.get(&id)
            && line.target == target
            && !matches!(line.line(), Line::Failed(_))
        {
            return;
        }
        let hidden = !client.revealed.contains(&id)
            && message
                .formatted
                .styles
                .iter()
                .any(|(_, _, style)| *style == crate::markdown::Style::Spoiler);
        let result = if hidden {
            ResultState::Finished(Err("Reveal the spoiler before translating."))
        } else if !client.online() {
            ResultState::Finished(Err("You're offline. Reconnect to translate this message."))
        } else {
            ResultState::Waiting(translate::start(
                &self.backend,
                &message.formatted.text,
                target,
            ))
        };
        let line = Inline {
            raw: message.raw.clone(),
            target,
            result,
        };
        if let Some(client) = self.client_mut() {
            client.translations.insert(id, line);
        }
    }
}
