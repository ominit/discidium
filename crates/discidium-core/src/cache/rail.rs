use std::collections::{BTreeSet, VecDeque};

use discidium_model::{GuildFolder, GuildId, UserSettings};

use super::{Cache, GuildInfo};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RailKey {
    Guild(GuildId),
    Folder(i64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RailDrop {
    Before(RailKey),
    After(RailKey),
    Into(i64),
}

#[derive(Clone, Debug)]
pub enum RailEntry<'a> {
    Guild(&'a GuildInfo),
    Folder {
        folder: &'a GuildFolder,
        guilds: Vec<&'a GuildInfo>,
    },
}

#[derive(Default)]
pub(super) struct Saves {
    confirmed: Option<Vec<GuildFolder>>,
    pending: VecDeque<(u64, Vec<GuildFolder>)>,
}

impl Cache {
    fn unfiled(&self) -> impl Iterator<Item = &GuildInfo> {
        let filed: BTreeSet<GuildId> = self
            .settings
            .folders
            .iter()
            .flatten()
            .flat_map(|folder| folder.guilds.iter().copied())
            .collect();
        let mut order = self.guild_order.iter();
        std::iter::from_fn(move || {
            if self.settings.folders.is_some() {
                order.next_back()
            } else {
                order.next()
            }
        })
        .filter(move |id| !filed.contains(id))
        .filter_map(|id| self.guilds.get(id))
    }

    pub fn rail(&self) -> Vec<RailEntry<'_>> {
        let mut entries: Vec<_> = self.unfiled().map(RailEntry::Guild).collect();
        for folder in self.settings.folders.iter().flatten() {
            let guilds: Vec<&GuildInfo> = folder
                .guilds
                .iter()
                .filter_map(|id| self.guilds.get(id))
                .collect();
            if folder.id.is_none() {
                entries.extend(guilds.into_iter().map(RailEntry::Guild));
            } else if !guilds.is_empty() {
                entries.push(RailEntry::Folder { folder, guilds });
            }
        }
        entries
    }

    fn moved_folders(&self, source: RailKey, destination: RailDrop) -> Option<Vec<GuildFolder>> {
        let mut folders: Vec<_> = self.unfiled().map(|guild| loose(guild.id)).collect();
        for folder in self.settings.folders.iter().flatten() {
            if folder.id.is_none() && folder.guilds.len() > 1 {
                folders.extend(folder.guilds.iter().copied().map(loose));
            } else {
                folders.push(folder.clone());
            }
        }

        let visible = |folders: &[GuildFolder]| {
            folders
                .iter()
                .flat_map(|folder| {
                    folder
                        .guilds
                        .iter()
                        .filter(|id| self.guilds.contains_key(id))
                        .map(|id| (folder.id, *id))
                })
                .collect::<Vec<_>>()
        };
        let before = visible(&folders);
        let target = match destination {
            RailDrop::Before(key) | RailDrop::After(key) => key,
            RailDrop::Into(id) => RailKey::Folder(id),
        };
        for key in [source, target] {
            let present = match key {
                RailKey::Guild(id) => self.guilds.contains_key(&id),
                RailKey::Folder(id) => before.iter().any(|(parent, _)| *parent == Some(id)),
            };
            if !present {
                return None;
            }
        }
        relocate(&mut folders, source, destination, target)?;
        (before != visible(&folders)).then_some(folders)
    }

    pub(crate) fn move_rail_item(
        &mut self,
        source: RailKey,
        destination: RailDrop,
        save: bool,
    ) -> bool {
        let Some(folders) = self.moved_folders(source, destination) else {
            return false;
        };
        self.version = self.version.wrapping_add(1);
        if save {
            let saves = &mut self.rail_saves;
            if saves.pending.is_empty() {
                saves.confirmed = self.settings.folders.take();
            }
            saves.pending.push_back((self.version, folders.clone()));
        }
        self.settings.folders = Some(folders);
        true
    }

    pub(crate) fn next_rail_save(&self) -> Option<(u64, UserSettings)> {
        let (revision, folders) = self.rail_saves.pending.front()?;
        Some((
            *revision,
            UserSettings {
                folders: Some(folders.clone()),
                ..UserSettings::default()
            },
        ))
    }

    pub(crate) fn finish_rail_save(&mut self, revision: u64, saved: bool, version: Option<u32>) {
        let saves = &mut self.rail_saves;
        let Some((_, folders)) = saves.pending.pop_front_if(|(id, _)| *id == revision) else {
            return;
        };
        if saved {
            self.settings.data_version = version.max(self.settings.data_version);
            saves.confirmed = Some(folders);
        }
        if saves.pending.is_empty() {
            if !saved {
                self.settings.folders = saves.confirmed.take();
                self.version = self.version.wrapping_add(1);
            }
            saves.confirmed = None;
        }
    }

    pub(super) fn update_settings(&mut self, mut settings: UserSettings, partial: bool) {
        if !partial || settings.folders.is_some() {
            let stale = settings
                .data_version
                .zip(self.settings.data_version)
                .is_some_and(|(incoming, known)| incoming <= known);
            if !stale {
                let saves = &mut self.rail_saves;
                let echo = saves.pending.front().is_some_and(|(_, folders)| {
                    settings.folders.as_ref() == Some(folders)
                        || settings.folders == saves.confirmed
                });
                if echo {
                    saves.confirmed = settings.folders.take();
                } else {
                    *saves = Saves::default();
                    self.settings.folders = settings.folders.take();
                }
                self.settings.data_version = settings.data_version;
            }
        }
        if partial {
            self.settings.take_status(settings);
        } else {
            settings.folders = self.settings.folders.take();
            settings.data_version = self.settings.data_version;
            self.settings = settings;
        }
    }
}

fn loose(id: GuildId) -> GuildFolder {
    GuildFolder {
        guilds: vec![id],
        ..GuildFolder::default()
    }
}

fn index(folders: &[GuildFolder], key: RailKey) -> Option<usize> {
    folders.iter().position(|folder| match key {
        RailKey::Guild(id) => folder.guilds.contains(&id),
        RailKey::Folder(id) => folder.id == Some(id),
    })
}

fn relocate(
    folders: &mut Vec<GuildFolder>,
    source: RailKey,
    destination: RailDrop,
    target: RailKey,
) -> Option<()> {
    let from = index(folders, source)?;
    let origin = folders.get_mut(from)?;
    let mut emptied = None;
    let item = if let RailKey::Guild(id) = source
        && origin.id.is_some()
    {
        origin.guilds.retain(|guild| *guild != id);
        if origin.guilds.is_empty() {
            emptied = origin.id;
        }
        loose(id)
    } else {
        folders.remove(from)
    };

    let to = index(folders, target)?;
    let folder = folders.get_mut(to)?;
    let after = usize::from(matches!(destination, RailDrop::After(_)));
    let nested = match target {
        RailKey::Folder(_) => {
            matches!(destination, RailDrop::Into(_)).then_some(folder.guilds.len())
        }
        RailKey::Guild(id) if folder.id.is_some() => {
            Some(folder.guilds.iter().position(|guild| *guild == id)? + after)
        }
        RailKey::Guild(_) => None,
    };
    if let Some(slot) = nested {
        let RailKey::Guild(id) = source else {
            return None;
        };
        folder.guilds.insert(slot, id);
    } else {
        folders.insert(to + after, item);
    }
    if let Some(id) = emptied {
        folders.retain(|folder| folder.id != Some(id) || !folder.guilds.is_empty());
    }
    Some(())
}

#[cfg(test)]
mod tests;
