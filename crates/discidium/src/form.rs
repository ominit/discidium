use std::sync::Arc;

use discidium_core::model::{ChannelId, GuildId, MessageId};
use discidium_core::{AppCommand, Cache, OptionKind};
use rune::TextEdit;
use serde_json::{Value, json};

const ACTION_ROW: u64 = 1;
const STRING_SELECT: u64 = 3;
const TEXT_INPUT: u64 = 4;
const TEXT_DISPLAY: u64 = 10;
const LABEL: u64 = 18;

pub enum Purpose {
    Command(AppCommand),
    Modal {
        form: Arc<Value>,
        rows: Vec<Row>,
    },
    Menu {
        message: MessageId,
        kind: u64,
        custom_id: String,
    },
}

pub struct Row {
    wrapper: u64,
    kind: u64,
    custom_id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Text {
        kind: OptionKind,
        multiline: bool,
    },
    Toggle(Option<bool>),
    Choice {
        options: Vec<(String, Value)>,
        chosen: Vec<usize>,
        max: usize,
    },
    Unsupported,
}

pub struct Field {
    pub name: String,
    pub label: String,
    pub hint: String,
    pub required: bool,
    pub input: Input,
    pub edit: TextEdit,
}

pub struct Form {
    pub title: String,
    pub subtitle: String,
    pub notes: Vec<String>,
    pub fields: Vec<Field>,
    pub error: Option<String>,
    pub action: &'static str,
    pub purpose: Purpose,
    pub channel: Option<ChannelId>,
}

fn string(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn number(value: &Value, name: &str) -> Option<u64> {
    value.get(name).and_then(Value::as_u64)
}

impl Form {
    fn new(title: String, subtitle: String, action: &'static str, purpose: Purpose) -> Self {
        Self {
            title,
            subtitle,
            notes: Vec::new(),
            fields: Vec::new(),
            error: None,
            action,
            purpose,
            channel: None,
        }
    }

    fn focus_first(mut self) -> Self {
        if let Some(field) = self
            .fields
            .iter_mut()
            .find(|field| matches!(field.input, Input::Text { .. }))
        {
            field.edit.focused = true;
        }
        self
    }

    pub fn command(command: AppCommand) -> Self {
        let fields = command
            .options
            .iter()
            .map(|option| {
                let input = if option.choices.is_empty() {
                    match option.kind {
                        OptionKind::Toggle => Input::Toggle(None),
                        OptionKind::File => Input::Unsupported,
                        kind @ (OptionKind::Text
                        | OptionKind::Integer
                        | OptionKind::Number
                        | OptionKind::User
                        | OptionKind::Channel
                        | OptionKind::Role
                        | OptionKind::Mentionable) => Input::Text {
                            kind,
                            multiline: false,
                        },
                    }
                } else {
                    Input::Choice {
                        options: option.choices.clone(),
                        chosen: Vec::new(),
                        max: 1,
                    }
                };
                Field {
                    name: option.name.clone(),
                    label: option.name.clone(),
                    hint: option.description.clone(),
                    required: option.required,
                    input,
                    edit: TextEdit::new(""),
                }
            })
            .collect();
        let mut form = Self::new(
            format!("/{}", command.name),
            format!("{} ({})", command.description, command.app),
            "Run",
            Purpose::Command(command),
        );
        form.fields = fields;
        form.focus_first()
    }

    pub fn modal(form: Arc<Value>) -> Self {
        let mut rows = Vec::new();
        let mut fields = Vec::new();
        let mut notes = Vec::new();
        let components = form.get("components").and_then(Value::as_array);
        for component in components.into_iter().flatten() {
            let wrapper = number(component, "type").unwrap_or_default();
            if wrapper == TEXT_DISPLAY {
                notes.push(string(component, "content"));
                continue;
            }
            let inner = match wrapper {
                ACTION_ROW => component.pointer("/components/0"),
                LABEL => component.get("component"),
                _ => None,
            };
            let Some(inner) = inner else {
                continue;
            };
            rows.push(Row {
                wrapper,
                kind: number(inner, "type").unwrap_or_default(),
                custom_id: string(inner, "custom_id"),
            });
            let labelled = if wrapper == LABEL { component } else { inner };
            let mut field = select_or_text(inner);
            field.label = string(labelled, "label");
            if wrapper == LABEL {
                field.hint = string(component, "description");
            }
            fields.push(field);
        }
        let channel = string(&form, "channel_id").parse().ok();
        let title = string(&form, "title");
        let app = form
            .pointer("/application/name")
            .and_then(Value::as_str)
            .unwrap_or("an app")
            .to_owned();
        let mut dialog = Self::new(
            title,
            format!("This form goes to {app}. Don't share passwords here."),
            "Submit",
            Purpose::Modal { form, rows },
        );
        dialog.channel = channel;
        dialog.fields = fields;
        dialog.notes = notes;
        dialog.focus_first()
    }

    pub fn menu(message: MessageId, menu: &Value) -> Self {
        let mut field = select_or_text(menu);
        field.label = string(menu, "placeholder");
        if field.label.is_empty() {
            field.label = "Make a selection".to_owned();
        }
        field.hint = String::new();
        let mut form = Self::new(
            field.label.clone(),
            String::new(),
            "Choose",
            Purpose::Menu {
                message,
                kind: number(menu, "type").unwrap_or(STRING_SELECT),
                custom_id: string(menu, "custom_id"),
            },
        );
        field.label = String::new();
        form.fields = vec![field];
        form.focus_first()
    }

    pub fn toggle(&mut self, field: usize, value: bool) {
        if let Some(Input::Toggle(chosen)) =
            self.fields.get_mut(field).map(|field| &mut field.input)
        {
            *chosen = (*chosen != Some(value)).then_some(value);
        }
    }

    pub fn choose(&mut self, field: usize, option: usize) {
        let Some(Input::Choice { chosen, max, .. }) =
            self.fields.get_mut(field).map(|field| &mut field.input)
        else {
            return;
        };
        if chosen.contains(&option) {
            chosen.retain(|picked| *picked != option);
        } else if *max == 1 {
            *chosen = vec![option];
        } else if chosen.len() < *max {
            chosen.push(option);
        }
    }

    pub fn answers(
        &self,
        cache: &Cache,
        guild: Option<GuildId>,
    ) -> Result<Vec<Option<Vec<Value>>>, String> {
        self.fields
            .iter()
            .map(|field| field.answer(cache, guild))
            .collect()
    }
}

pub fn command_values(form: &Form, answers: Vec<Option<Vec<Value>>>) -> Vec<(String, Value)> {
    form.fields
        .iter()
        .zip(answers)
        .filter_map(|(field, answer)| Some((field.name.clone(), answer?.into_iter().next()?)))
        .collect()
}

pub fn modal_components(rows: &[Row], answers: Vec<Option<Vec<Value>>>) -> Vec<Value> {
    rows.iter()
        .zip(answers)
        .map(|(row, answer)| {
            let answer = answer.unwrap_or_default();
            let mut inner = json!({ "type": row.kind, "custom_id": row.custom_id });
            if let Some(inner) = inner.as_object_mut() {
                if row.kind == TEXT_INPUT {
                    let value = answer.into_iter().next().unwrap_or_else(|| json!(""));
                    inner.insert("value".to_owned(), value);
                } else {
                    inner.insert("values".to_owned(), answer.into());
                }
            }
            if row.wrapper == LABEL {
                json!({ "type": LABEL, "component": inner })
            } else {
                json!({ "type": ACTION_ROW, "components": [inner] })
            }
        })
        .collect()
}

fn select_or_text(component: &Value) -> Field {
    let kind = number(component, "type").unwrap_or_default();
    let input = match kind {
        TEXT_INPUT => Input::Text {
            kind: OptionKind::Text,
            multiline: number(component, "style") == Some(2),
        },
        STRING_SELECT => {
            let options: Vec<&Value> = component
                .get("options")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .collect();
            Input::Choice {
                chosen: options
                    .iter()
                    .enumerate()
                    .filter(|(_, option)| {
                        option.get("default").and_then(Value::as_bool) == Some(true)
                    })
                    .map(|(index, _)| index)
                    .collect(),
                options: options
                    .into_iter()
                    .map(|option| (string(option, "label"), json!(string(option, "value"))))
                    .collect(),
                max: number(component, "max_values")
                    .and_then(|max| usize::try_from(max).ok())
                    .unwrap_or(1),
            }
        }
        5 => plain(OptionKind::User),
        6 => plain(OptionKind::Role),
        7 => plain(OptionKind::Mentionable),
        8 => plain(OptionKind::Channel),
        _ => Input::Unsupported,
    };
    let required = component
        .get("required")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| number(component, "min_values") != Some(0));
    Field {
        name: string(component, "custom_id"),
        label: String::new(),
        hint: string(component, "placeholder"),
        required,
        input,
        edit: TextEdit::new(string(component, "value")),
    }
}

const fn plain(kind: OptionKind) -> Input {
    Input::Text {
        kind,
        multiline: false,
    }
}

impl Field {
    fn answer(&self, cache: &Cache, guild: Option<GuildId>) -> Result<Option<Vec<Value>>, String> {
        let answer = match &self.input {
            Input::Toggle(value) => value.map(|value| vec![json!(value)]),
            Input::Choice {
                options, chosen, ..
            } => (!chosen.is_empty()).then(|| {
                chosen
                    .iter()
                    .filter_map(|index| options.get(*index))
                    .map(|(_, value)| value.clone())
                    .collect()
            }),
            Input::Text { kind, .. } => {
                let text = self.edit.text.trim();
                if text.is_empty() {
                    None
                } else {
                    Some(vec![self.parse(*kind, text, cache, guild)?])
                }
            }
            Input::Unsupported => None,
        };
        if answer.is_none() && self.required {
            return Err(match self.input {
                Input::Unsupported => format!(
                    "{} can't be filled in here yet. Use the official app for this.",
                    self.title()
                ),
                Input::Text { .. } | Input::Toggle(_) | Input::Choice { .. } => {
                    format!("{} is required.", self.title())
                }
            });
        }
        Ok(answer)
    }

    fn title(&self) -> &str {
        if self.label.is_empty() {
            "This"
        } else {
            &self.label
        }
    }

    fn parse(
        &self,
        kind: OptionKind,
        text: &str,
        cache: &Cache,
        guild: Option<GuildId>,
    ) -> Result<Value, String> {
        let id = text.trim_matches(|c: char| !c.is_ascii_digit());
        let id = (id.len() >= 15 || id == text)
            .then(|| id.parse::<u64>().ok())
            .flatten();
        let role = || {
            let name = text.trim_start_matches('@').to_lowercase();
            let info = cache.guild(guild?)?;
            info.roles
                .iter()
                .find(|role| role.name.to_lowercase() == name)
                .map(|role| role.id.get())
        };
        let user = || match cache.find_users(guild, text).as_slice() {
            [] => Ok(None),
            [only] => Ok(Some(only.id.get())),
            several => {
                let names: Vec<String> = several
                    .iter()
                    .map(|user| format!("@{}", user.username))
                    .collect();
                Err(format!(
                    "More than one person here is called {text}. Use a username: {}.",
                    names.join(", ")
                ))
            }
        };
        let missing = |what: &str| format!("There's no {what} called {text} here.");
        match kind {
            OptionKind::Text | OptionKind::Toggle | OptionKind::File => Ok(json!(text)),
            OptionKind::Integer => text
                .parse::<i64>()
                .map(|number| json!(number))
                .map_err(|_invalid| format!("{} needs a whole number.", self.title())),
            OptionKind::Number => text
                .parse::<f64>()
                .ok()
                .filter(|number| number.is_finite())
                .map(|number| json!(number))
                .ok_or_else(|| format!("{} needs a number.", self.title())),
            OptionKind::User => user()?
                .or(id)
                .map(snowflake)
                .ok_or_else(|| missing("person")),
            OptionKind::Role => role().or(id).map(snowflake).ok_or_else(|| missing("role")),
            OptionKind::Mentionable => user()?
                .or_else(role)
                .or(id)
                .map(snowflake)
                .ok_or_else(|| missing("person or role")),
            OptionKind::Channel => channel(cache, guild, text)
                .map(ChannelId::get)
                .or(id)
                .map(snowflake)
                .ok_or_else(|| missing("channel")),
        }
    }
}

fn snowflake(id: u64) -> Value {
    json!(id.to_string())
}

fn channel(cache: &Cache, guild: Option<GuildId>, text: &str) -> Option<ChannelId> {
    let name = text.trim_start_matches('#').to_lowercase();
    cache
        .channel_entries(guild?)
        .into_iter()
        .map(|entry| entry.channel)
        .find(|channel| {
            channel
                .name
                .as_deref()
                .is_some_and(|label| label.to_lowercase() == name)
        })
        .map(|channel| channel.id)
}

#[cfg(test)]
mod tests;
