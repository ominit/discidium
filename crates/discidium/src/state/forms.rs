use std::sync::Arc;

use discidium_core::model::MessageId;
use rune::TextEdit;
use serde_json::Value;

use super::{ClientScreen, Screen, State};
use crate::form::{Form, Purpose, command_values, modal_components};

impl State {
    pub fn form_field(&mut self, index: usize) -> &mut TextEdit {
        let form = match &mut self.screen {
            Screen::Client(client) => client.form.as_mut(),
            Screen::Starting | Screen::Login(_) => None,
        };
        match form.and_then(|form| form.fields.get_mut(index)) {
            Some(field) => &mut field.edit,
            None => &mut self.scratch,
        }
    }

    pub fn toggle_form(&mut self, field: usize, value: bool) {
        if let Some(form) = self.client_mut().and_then(|client| client.form.as_mut()) {
            form.toggle(field, value);
        }
    }

    pub fn choose_form(&mut self, field: usize, option: usize) {
        if let Some(form) = self.client_mut().and_then(|client| client.form.as_mut()) {
            form.choose(field, option);
        }
    }

    pub fn close_form(&mut self) {
        if let Some(client) = self.client_mut() {
            client.form = None;
            client.composer.focused = true;
        }
    }

    pub fn open_menu(&mut self, message: MessageId, menu: &Value) {
        if let Some(client) = self.client_mut() {
            client.show_form(Form::menu(message, menu));
        }
    }

    pub fn submit_form(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(mut form) = client.form.take() else {
            return;
        };
        let Some(channel) = form.channel else {
            return;
        };
        let cache = client.session.cache();
        let guild = cache.channel(channel).and_then(|channel| channel.guild_id);
        let answers = form.answers(&cache, guild);
        drop(cache);
        let answers = match answers {
            Ok(answers) => answers,
            Err(error) => {
                form.error = Some(error);
                client.form = Some(form);
                return;
            }
        };
        match &form.purpose {
            Purpose::Command(command) => {
                let values = command_values(&form, answers);
                client.session.run_command(channel, command, &values);
            }
            Purpose::Modal { form, rows } => {
                client
                    .session
                    .submit_form(form, &modal_components(rows, answers));
            }
            Purpose::Menu {
                message,
                kind,
                custom_id,
            } => {
                let values: Vec<Value> = answers.into_iter().flatten().flatten().collect();
                client
                    .session
                    .choose(channel, *message, (*kind, custom_id), &values);
            }
        }
        client.composer.focused = true;
    }
}

impl ClientScreen {
    pub(super) fn show_form(&mut self, mut form: Form) {
        form.channel = form.channel.or(self.channel);
        self.completion = None;
        self.composer.focused = false;
        self.form = Some(form);
    }

    pub(super) fn open_modal(&mut self, form: Arc<Value>) {
        self.show_form(Form::modal(form));
    }

    pub(super) fn open_command(&mut self, key: &str) {
        let Some(channel) = self.channel else {
            return;
        };
        let command = self
            .session
            .cache()
            .commands(channel)
            .find(|command| command.key() == key)
            .cloned();
        if let Some(command) = command {
            self.composer.clear();
            self.last_draft.clear();
            self.show_form(Form::command(command));
        }
    }
}
