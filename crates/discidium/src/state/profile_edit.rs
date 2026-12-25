use discidium_core::ProfileChanges;

use super::pictures::Chosen;
use super::*;

const LONGEST_NAME: usize = 32;
const LONGEST_PRONOUNS: usize = 40;
pub const LONGEST_ABOUT: usize = 190;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Pronouns,
    About,
    Accent,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    pub name: String,
    pub pronouns: String,
    pub about: String,
    pub accent: Option<u32>,
    pub avatar: Option<String>,
    pub banner: Option<String>,
}

pub struct ProfileEdit {
    pub guild: Option<GuildId>,
    pub saved: Saved,
    pub name: TextEdit,
    pub pronouns: TextEdit,
    pub about: TextEdit,
    pub accent: TextEdit,
    pub avatar: Option<Option<Chosen>>,
    pub banner: Option<Option<Chosen>>,
    pub saving: bool,
    pub error: Option<String>,
}

pub fn read_color(text: &str) -> Result<Option<u32>, ()> {
    let digits = text.trim().trim_start_matches('#');
    if digits.is_empty() {
        return Ok(None);
    }
    if digits.len() != 6 {
        return Err(());
    }
    u32::from_str_radix(digits, 16)
        .map(Some)
        .map_err(|_not_hex| ())
}

fn written(saved: &str, edit: &TextEdit) -> Option<String> {
    let now = edit.text.trim();
    (now != saved).then(|| now.to_owned())
}

impl ProfileEdit {
    fn new(guild: Option<GuildId>, saved: Saved) -> Self {
        Self {
            guild,
            name: TextEdit::new(saved.name.clone()),
            pronouns: TextEdit::new(saved.pronouns.clone()),
            about: TextEdit::new(saved.about.clone()),
            accent: TextEdit::new(
                saved
                    .accent
                    .map(|color| format!("#{color:06x}"))
                    .unwrap_or_default(),
            ),
            saved,
            avatar: None,
            banner: None,
            saving: false,
            error: None,
        }
    }

    pub fn color(&self) -> Option<u32> {
        read_color(&self.accent.text).ok().flatten()
    }

    pub fn changes(&self) -> Result<ProfileChanges, String> {
        let too_long = |edit: &TextEdit, most: usize| edit.text.trim().chars().count() > most;
        if too_long(&self.name, LONGEST_NAME) {
            return Err(format!("Names can have at most {LONGEST_NAME} characters."));
        }
        if too_long(&self.pronouns, LONGEST_PRONOUNS) {
            return Err(format!(
                "Pronouns can have at most {LONGEST_PRONOUNS} characters."
            ));
        }
        if too_long(&self.about, LONGEST_ABOUT) {
            return Err(format!(
                "About me can have at most {LONGEST_ABOUT} characters."
            ));
        }
        let accent = read_color(&self.accent.text)
            .map_err(|()| "Write the color like #5865f2.".to_owned())?;
        let picture = |change: &Option<Option<Chosen>>| {
            let change = change.as_ref()?;
            Some(change.as_ref().map(|chosen| chosen.picture.clone()))
        };
        Ok(ProfileChanges {
            name: written(&self.saved.name, &self.name)
                .map(|name| Some(name).filter(|name| !name.is_empty())),
            avatar: picture(&self.avatar),
            banner: picture(&self.banner),
            about: written(&self.saved.about, &self.about),
            pronouns: written(&self.saved.pronouns, &self.pronouns),
            accent: (accent != self.saved.accent).then_some(accent),
        })
    }

    pub fn is_changed(&self) -> bool {
        self.changes().map_or(true, |changes| !changes.is_empty())
    }
}

fn saved(cache: &Cache, guild: Option<GuildId>) -> Option<Saved> {
    let me = cache.me()?;
    let profile = cache.profile(me.id, guild);
    let text = |field: &Option<String>| field.clone().unwrap_or_default();
    let Some(guild) = guild else {
        let written = profile.and_then(|profile| profile.user_profile.as_ref());
        return Some(Saved {
            name: text(&me.global_name),
            pronouns: written.map(|own| text(&own.pronouns)).unwrap_or_default(),
            about: written.map(|own| text(&own.bio)).unwrap_or_default(),
            accent: me.accent_color,
            avatar: me.avatar_url(256),
            banner: me.banner.as_ref().map(|hash| {
                format!(
                    "https://cdn.discordapp.com/banners/{}/{hash}.png?size=600",
                    me.id
                )
            }),
        });
    };
    let written = profile.and_then(|profile| profile.guild_member_profile.as_ref());
    let member = profile.and_then(|profile| profile.guild_member.as_ref());
    let base = format!("https://cdn.discordapp.com/guilds/{guild}/users/{}", me.id);
    Some(Saved {
        name: String::new(),
        pronouns: written.map(|own| text(&own.pronouns)).unwrap_or_default(),
        about: written.map(|own| text(&own.bio)).unwrap_or_default(),
        accent: None,
        avatar: member
            .and_then(|member| member.avatar.as_ref())
            .map(|hash| format!("{base}/avatars/{hash}.png?size=256")),
        banner: member
            .and_then(|member| member.banner.as_ref())
            .map(|hash| format!("{base}/banners/{hash}.png?size=600")),
    })
}

impl State {
    pub(super) fn open_profile_edit(&mut self) {
        let unfinished = self
            .client()
            .and_then(|client| client.profile_edit.as_ref())
            .is_some_and(ProfileEdit::is_changed);
        if !unfinished {
            self.edit_profile_of(None);
        }
    }

    pub fn edit_profile_of(&mut self, guild: Option<GuildId>) {
        if let Some(client) = self.client_mut() {
            let me = client.session.cache().me().map(|me| me.id);
            if let Some(me) = me {
                client.session.load_profile(me, guild);
            }
            let saved = saved(&client.session.cache(), guild);
            client.profile_edit = saved.map(|saved| ProfileEdit::new(guild, saved));
        }
        self.request_profile_pictures();
    }

    fn request_profile_pictures(&mut self) {
        let pictures: Vec<String> = self
            .client()
            .and_then(|client| client.profile_edit.as_ref())
            .into_iter()
            .flat_map(|edit| [edit.saved.avatar.clone(), edit.saved.banner.clone()])
            .flatten()
            .collect();
        for url in pictures {
            self.images.request(&url, 300.0);
        }
    }

    pub(super) fn own_profile_loaded(&mut self) {
        let Some(edit) = self
            .client()
            .and_then(|client| client.profile_edit.as_ref())
        else {
            return;
        };
        if !edit.is_changed() {
            self.edit_profile_of(edit.guild);
        }
    }

    pub fn profile_field(&mut self, field: Field) -> &mut TextEdit {
        let edit = match &mut self.screen {
            Screen::Client(client) => client.profile_edit.as_mut(),
            Screen::Starting | Screen::Login(_) => None,
        };
        match (edit, field) {
            (Some(edit), Field::Name) => &mut edit.name,
            (Some(edit), Field::Pronouns) => &mut edit.pronouns,
            (Some(edit), Field::About) => &mut edit.about,
            (Some(edit), Field::Accent) => &mut edit.accent,
            (None, _) => &mut self.scratch,
        }
    }

    pub fn set_profile_picture(&mut self, avatar: bool, change: Option<Option<Chosen>>) {
        if let Some(edit) = self
            .client_mut()
            .and_then(|client| client.profile_edit.as_mut())
        {
            if avatar {
                edit.avatar = change;
            } else {
                edit.banner = change;
            }
        }
    }

    pub fn reset_profile(&mut self) {
        if let Some(guild) = self
            .client()
            .and_then(|client| client.profile_edit.as_ref())
            .map(|edit| edit.guild)
        {
            self.edit_profile_of(guild);
        }
    }

    pub fn save_profile(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(edit) = client.profile_edit.as_mut().filter(|edit| !edit.saving) else {
            return;
        };
        match edit.changes() {
            Ok(changes) if changes.is_empty() => {}
            Ok(changes) => {
                edit.saving = true;
                edit.error = None;
                client.session.save_profile(edit.guild, &changes);
            }
            Err(error) => edit.error = Some(error),
        }
    }

    pub(super) fn profile_saved(&mut self, problem: Option<String>) {
        let Some(edit) = self
            .client_mut()
            .and_then(|client| client.profile_edit.as_mut())
        else {
            return;
        };
        edit.saving = false;
        match problem {
            Some(problem) => edit.error = Some(problem),
            None => self.reset_profile(),
        }
    }
}

#[cfg(test)]
mod tests;
