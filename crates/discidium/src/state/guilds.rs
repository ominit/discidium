use std::path::Path;
use std::sync::Arc;

use discidium_core::RoleMove;
use discidium_core::http::{ServerRequest, image_data};
use discidium_core::model::{GuildId, Permissions, Role, RoleId};
use rune::{FileDialogOptions, TextEdit, Tx};
use serde_json::{Map, Value, json};

use super::password_login::focused;
use super::servers::{Dialog, Page, ServerTab, written};
use super::{ClientScreen, Inbox, State};

pub const ICON_PT: f32 = 80.0;
const BIGGEST_ICON: u64 = 10 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewIcon {
    pub preview: String,
    data: String,
}

pub struct NewServerDialog {
    pub name: TextEdit,
    pub icon: Option<NewIcon>,
}

pub struct DeleteServerDialog {
    pub guild: GuildId,
    pub typed: TextEdit,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum IconChange {
    #[default]
    Keep,
    Remove,
    Replace(NewIcon),
}

pub struct ServerEditor {
    pub guild: GuildId,
    pub name: TextEdit,
    pub icon: IconChange,
}

impl ServerEditor {
    pub fn changes(&self, name: Option<&str>) -> Map<String, Value> {
        let mut changes = Map::new();
        if let Some(wanted) = written(&self.name)
            && name != Some(wanted.as_str())
        {
            changes.insert("name".to_owned(), json!(wanted));
        }
        match &self.icon {
            IconChange::Keep => {}
            IconChange::Remove => {
                changes.insert("icon".to_owned(), Value::Null);
            }
            IconChange::Replace(icon) => {
                changes.insert("icon".to_owned(), json!(icon.data));
            }
        }
        changes
    }
}

pub struct RoleEditor {
    pub guild: GuildId,
    pub role: RoleId,
    pub name: TextEdit,
    pub color: TextEdit,
    pub hoist: bool,
    pub mentionable: bool,
    pub permissions: Permissions,
}

pub(super) struct RoleDraft {
    name: Option<String>,
    color: Option<String>,
    hoist: Option<bool>,
    mentionable: Option<bool>,
    permissions: Permissions,
    changed_bits: u64,
}

impl RoleDraft {
    fn take(editor: &RoleEditor, role: &Role) -> Option<Self> {
        let name = (editor.name.text != role.name).then(|| editor.name.text.clone());
        let color = (editor.color.text != hex(role.color)).then(|| editor.color.text.clone());
        let hoist = (editor.hoist != role.hoist).then_some(editor.hoist);
        let mentionable = (editor.mentionable != role.mentionable).then_some(editor.mentionable);
        let changed_bits = editor.permissions.0 ^ role.permissions.0;
        (name.is_some()
            || color.is_some()
            || hoist.is_some()
            || mentionable.is_some()
            || changed_bits != 0)
            .then_some(Self {
                name,
                color,
                hoist,
                mentionable,
                permissions: editor.permissions,
                changed_bits,
            })
    }

    fn restore(self, editor: &mut RoleEditor) {
        if let Some(name) = self.name {
            editor.name = TextEdit::new(name);
        }
        if let Some(color) = self.color {
            editor.color = TextEdit::new(color);
        }
        editor.hoist = self.hoist.unwrap_or(editor.hoist);
        editor.mentionable = self.mentionable.unwrap_or(editor.mentionable);
        editor.permissions.0 =
            (editor.permissions.0 & !self.changed_bits) | (self.permissions.0 & self.changed_bits);
    }
}

pub fn hex(color: u32) -> String {
    if color == 0 {
        String::new()
    } else {
        format!("#{color:06x}")
    }
}

impl RoleEditor {
    fn new(guild: GuildId, role: &Role) -> Self {
        Self {
            guild,
            role: role.id,
            name: TextEdit::new(role.name.clone()),
            color: TextEdit::new(hex(role.color)),
            hoist: role.hoist,
            mentionable: role.mentionable,
            permissions: role.permissions,
        }
    }

    pub fn chosen_color(&self) -> Option<u32> {
        let typed = self.color.text.trim().trim_start_matches('#');
        if typed.is_empty() {
            return Some(0);
        }
        (typed.len() == 6)
            .then(|| u32::from_str_radix(typed, 16).ok())
            .flatten()
    }

    pub fn changes(&self, role: &Role) -> Map<String, Value> {
        let mut changes = Map::new();
        if self.permissions != role.permissions {
            changes.insert("permissions".to_owned(), json!(self.permissions));
        }
        if role.id == self.guild.cast() {
            return changes;
        }
        if let Some(name) = written(&self.name)
            && name != role.name
        {
            changes.insert("name".to_owned(), json!(name));
        }
        if let Some(color) = self.chosen_color()
            && color != role.color
        {
            changes.insert("color".to_owned(), json!(color));
        }
        if self.hoist != role.hoist {
            changes.insert("hoist".to_owned(), json!(self.hoist));
        }
        if self.mentionable != role.mentionable {
            changes.insert("mentionable".to_owned(), json!(self.mentionable));
        }
        changes
    }
}

fn read_icon(path: &Path) -> Result<(Vec<u8>, String), String> {
    let size = std::fs::metadata(path)
        .map_err(|error| error.to_string())?
        .len();
    if size > BIGGEST_ICON {
        return Err("it's bigger than 10 MB".to_owned());
    }
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let data = image_data(&bytes).ok_or("it's not a PNG, JPEG, GIF or WebP picture")?;
    Ok((bytes, data))
}

impl State {
    pub fn new_server(&mut self) {
        if let Some(client) = self.client_mut() {
            client.join = None;
            client
                .manage
                .open(Dialog::NewServer(Box::new(NewServerDialog {
                    name: focused(TextEdit::new("")),
                    icon: None,
                })));
        }
    }

    pub fn submit_new_server(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if client.manage.busy.is_some() {
            return;
        }
        let Some(Dialog::NewServer(dialog)) = &client.manage.dialog else {
            return;
        };
        let Some(name) = written(&dialog.name).filter(|name| name.chars().count() >= 2) else {
            client.manage.error = Some("The name needs at least 2 characters.".to_owned());
            return;
        };
        let icon = dialog.icon.as_ref().map(|icon| icon.data.clone());
        client.run(ServerRequest::CreateServer { name, icon }, None);
    }

    pub fn choose_icon(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Choose a server icon".to_owned(),
            ..FileDialogOptions::default()
        };
        tx.open_files(options, |s: &mut Self, answer, _tx| match answer {
            Ok(Some(paths)) => {
                if let Some(path) = paths.into_iter().next() {
                    s.load_icon(path);
                }
            }
            Ok(None) => {}
            Err(error) => s.icon_failed(format!("Couldn't open the file picker: {error}")),
        });
    }

    pub fn load_icon(&mut self, path: std::path::PathBuf) {
        let inbox = self.inbox_tx.clone();
        let wake = Arc::clone(&self.backend.wake);
        self.backend.runtime.spawn_blocking(move || {
            if inbox.send(Inbox::ServerIcon(read_icon(&path))).is_ok() {
                wake();
            }
        });
    }

    fn icon_failed(&mut self, problem: String) {
        if let Some(client) = self.client_mut() {
            client.manage.error = Some(problem);
        }
    }

    pub(super) fn icon_loaded(&mut self, loaded: Result<(Vec<u8>, String), String>) {
        let (bytes, data) = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                self.icon_failed(format!("Couldn't use that picture: {error}."));
                return;
            }
        };
        self.staged_files += 1;
        let preview = format!("icon:{}", self.staged_files);
        self.images.expect(&preview, ICON_PT);
        self.images.loaded(preview.clone(), bytes);
        let Some(client) = self.client_mut() else {
            return;
        };
        client.manage.error = None;
        let icon = NewIcon { preview, data };
        if let Some(Dialog::NewServer(dialog)) = &mut client.manage.dialog {
            dialog.icon = Some(icon);
        } else if let Some(editor) = &mut client.manage.server {
            editor.icon = IconChange::Replace(icon);
        }
    }

    pub fn remove_icon(&mut self) {
        if let Some(editor) = self
            .client_mut()
            .and_then(|client| client.manage.server.as_mut())
        {
            editor.icon = IconChange::Remove;
        }
    }

    pub fn save_server(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(editor) = &client.manage.server else {
            return;
        };
        let guild = editor.guild;
        let cache = client.session.cache();
        let changes = editor.changes(cache.guild(guild).and_then(|info| info.name.as_deref()));
        drop(cache);
        if client.manage.busy.is_none() && !changes.is_empty() {
            client.run(ServerRequest::EditServer { guild, changes }, None);
        }
    }

    pub fn delete_server(&mut self, guild: GuildId) {
        if let Some(client) = self.client_mut() {
            client.context = None;
            client
                .manage
                .open(Dialog::DeleteServer(Box::new(DeleteServerDialog {
                    guild,
                    typed: focused(TextEdit::new("")),
                })));
        }
    }

    pub fn submit_delete_server(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(Dialog::DeleteServer(dialog)) = &client.manage.dialog else {
            return;
        };
        let guild = dialog.guild;
        let named = client
            .session
            .cache()
            .guild(guild)
            .and_then(|info| info.name.clone());
        if client.manage.busy.is_some() {
            return;
        }
        if named.as_deref().map(str::trim) == Some(dialog.typed.text.trim()) {
            client.run(ServerRequest::DeleteServer { guild }, None);
        } else {
            client.manage.error = Some("That doesn't match the server's name.".to_owned());
        }
    }

    pub fn new_role(&mut self, guild: GuildId) {
        if let Some(client) = self.client_mut()
            && client.manage.busy.is_none()
        {
            client.run(ServerRequest::CreateRole { guild }, None);
        }
    }

    pub fn choose_role(&mut self, guild: GuildId, role: RoleId) {
        if let Some(client) = self.client_mut() {
            client.manage.error = None;
            client.edit_role(guild, role);
        }
    }

    pub fn change_role(&mut self, change: impl FnOnce(&mut RoleEditor)) {
        if let Some(editor) = self
            .client_mut()
            .and_then(|client| client.manage.role.as_mut())
        {
            change(editor);
        }
    }

    pub fn save_role(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(editor) = &client.manage.role else {
            return;
        };
        if editor.chosen_color().is_none() {
            client.manage.error = Some("Write the color like #5865f2.".to_owned());
            return;
        }
        let (guild, role) = (editor.guild, editor.role);
        let cache = client.session.cache();
        let changes = cache
            .roles(guild)
            .into_iter()
            .find(|known| known.id == role)
            .map(|known| editor.changes(known))
            .unwrap_or_default();
        drop(cache);
        if client.manage.busy.is_none() && !changes.is_empty() {
            client.run(
                ServerRequest::EditRole {
                    guild,
                    role,
                    changes,
                },
                None,
            );
        }
    }

    pub fn hover_role(&mut self, target: Option<(RoleId, RoleId)>) {
        if let Some(client) = self.client_mut() {
            client.manage.role_drop = target;
        }
    }

    pub fn move_role(&mut self, guild: GuildId, role: RoleId, destination: RoleMove) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if client.manage.page != Some(Page::Server(guild, ServerTab::Roles))
            || client.manage.dialog.is_some()
            || client.manage.busy.is_some()
        {
            return;
        }
        let places = client
            .session
            .cache()
            .role_positions(guild, role, destination);
        if !places.is_empty() {
            client.run(ServerRequest::ArrangeRoles { guild, places }, None);
        }
    }
}

impl ClientScreen {
    pub(super) fn edit_role(&mut self, guild: GuildId, role: RoleId) {
        let target = (guild, role);
        if self
            .manage
            .role
            .as_ref()
            .is_some_and(|open| (open.guild, open.role) == target)
        {
            return;
        }
        let cache = self.session.cache();
        let Some(mut editor) = cache
            .roles(guild)
            .into_iter()
            .find(|known| known.id == role)
            .map(|known| RoleEditor::new(guild, known))
        else {
            return;
        };
        if let Some(previous) = self.manage.role.take() {
            let key = (previous.guild, previous.role);
            if let Some(known) = cache
                .roles(key.0)
                .into_iter()
                .find(|known| known.id == key.1)
                && let Some(draft) = RoleDraft::take(&previous, known)
            {
                self.manage.role_drafts.insert(key, draft);
            }
        }
        drop(cache);
        if let Some(draft) = self.manage.role_drafts.remove(&target) {
            draft.restore(&mut editor);
        }
        self.manage.role = Some(editor);
    }

    pub(super) fn open_editor(&mut self, guild: GuildId, tab: ServerTab) {
        if tab != ServerTab::Overview {
            return;
        }
        let name = self
            .session
            .cache()
            .guild(guild)
            .and_then(|info| info.name.clone())
            .unwrap_or_default();
        self.manage.server = Some(ServerEditor {
            guild,
            name: TextEdit::new(name),
            icon: IconChange::Keep,
        });
    }

    pub(super) fn server_saved(&mut self) {
        if let Some(editor) = &mut self.manage.server {
            editor.icon = IconChange::Keep;
        }
    }
}
