use std::sync::Arc;

use serde_json::{Value, json};

const CHAT_INPUT: u64 = 1;
const SUBCOMMAND: u64 = 1;
const SUBCOMMAND_GROUP: u64 = 2;

#[derive(Clone, Debug, PartialEq)]
pub struct AppCommand {
    pub name: String,
    pub description: String,
    pub app: String,
    pub options: Vec<CommandOption>,
    path: Vec<(u64, String)>,
    root: Arc<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionKind {
    Text,
    Integer,
    Number,
    Toggle,
    User,
    Channel,
    Role,
    Mentionable,
    File,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommandOption {
    pub name: String,
    pub description: String,
    pub kind: OptionKind,
    pub required: bool,
    pub choices: Vec<(String, Value)>,
    code: u64,
}

fn text(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn shown(value: &Value, name: &str) -> String {
    let localized = text(value, &format!("{name}_localized"));
    if localized.is_empty() {
        text(value, name)
    } else {
        localized
    }
}

fn list<'a>(value: &'a Value, name: &str) -> &'a [Value] {
    value
        .get(name)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn kind(value: &Value) -> u64 {
    value.get("type").and_then(Value::as_u64).unwrap_or(1)
}

pub fn read_index(index: &Value) -> Vec<AppCommand> {
    let app = |id: &str| {
        list(index, "applications")
            .iter()
            .find(|app| app.get("id").and_then(Value::as_str) == Some(id))
            .map(|app| text(app, "name"))
            .unwrap_or_default()
    };
    list(index, "application_commands")
        .iter()
        .filter(|command| kind(command) == CHAT_INPUT)
        .filter(|command| {
            command
                .pointer("/permissions/user")
                .and_then(Value::as_bool)
                != Some(false)
        })
        .flat_map(|command| {
            let app = app(&text(command, "application_id"));
            flatten(&Arc::new(command.clone()), &app)
        })
        .collect()
}

fn flatten(root: &Arc<Value>, app: &str) -> Vec<AppCommand> {
    let mut found = Vec::new();
    let mut open = vec![(root.as_ref(), Vec::new(), shown(root, "name"))];
    while let Some((node, path, name)) = open.pop() {
        let nested: Vec<&Value> = list(node, "options")
            .iter()
            .filter(|option| matches!(kind(option), SUBCOMMAND | SUBCOMMAND_GROUP))
            .collect();
        if nested.is_empty() {
            found.push(AppCommand {
                name,
                description: shown(node, "description"),
                app: app.to_owned(),
                options: list(node, "options").iter().filter_map(option).collect(),
                path,
                root: Arc::clone(root),
            });
            continue;
        }
        for child in nested.into_iter().rev() {
            let mut path = path.clone();
            path.push((kind(child), text(child, "name")));
            open.push((child, path, format!("{name} {}", shown(child, "name"))));
        }
    }
    found
}

fn option(value: &Value) -> Option<CommandOption> {
    let code = kind(value);
    let kind = match code {
        3 => OptionKind::Text,
        4 => OptionKind::Integer,
        5 => OptionKind::Toggle,
        6 => OptionKind::User,
        7 => OptionKind::Channel,
        8 => OptionKind::Role,
        9 => OptionKind::Mentionable,
        10 => OptionKind::Number,
        11 => OptionKind::File,
        _ => return None,
    };
    Some(CommandOption {
        name: text(value, "name"),
        description: shown(value, "description"),
        kind,
        required: value.get("required").and_then(Value::as_bool) == Some(true),
        choices: list(value, "choices")
            .iter()
            .filter_map(|choice| Some((shown(choice, "name"), choice.get("value")?.clone())))
            .collect(),
        code,
    })
}

impl AppCommand {
    pub fn key(&self) -> String {
        format!("{}:{}", text(&self.root, "id"), self.name)
    }

    pub(crate) fn application(&self) -> Value {
        self.root
            .get("application_id")
            .cloned()
            .unwrap_or(Value::Null)
    }

    pub(crate) fn data(&self, values: &[(String, Value)]) -> Value {
        let mut options: Vec<Value> = self
            .options
            .iter()
            .filter_map(|option| {
                let (_, value) = values.iter().find(|(name, _)| *name == option.name)?;
                Some(json!({ "type": option.code, "name": option.name, "value": value }))
            })
            .collect();
        for (kind, name) in self.path.iter().rev() {
            options = vec![json!({ "type": kind, "name": name, "options": options })];
        }
        let mut data = json!({
            "version": self.root.get("version"),
            "id": self.root.get("id"),
        });
        if let Some(data) = data.as_object_mut() {
            if let Some(guild) = self.root.get("guild_id").filter(|guild| !guild.is_null()) {
                data.insert("guild_id".to_owned(), guild.clone());
            }
            data.insert("name".to_owned(), text(&self.root, "name").into());
            data.insert("type".to_owned(), CHAT_INPUT.into());
            data.insert("options".to_owned(), options.into());
            data.insert("application_command".to_owned(), self.root.as_ref().clone());
            data.insert("attachments".to_owned(), json!([]));
        }
        data
    }
}

#[cfg(test)]
mod tests;
