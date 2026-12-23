use std::time::Duration;

use discidium_model::gateway::RequestGuildMembers;
use tokio::task::JoinHandle;

use super::*;

const PAUSE: Duration = Duration::from_millis(200);
const AT_ONCE: usize = 10;
const PACE: Duration = Duration::from_millis(600);
const MOST_MATCHES: u32 = 100;

pub struct PeopleSearch(JoinHandle<()>);

impl Drop for PeopleSearch {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Session {
    pub fn find_people(&self, name: &str) -> Option<PeopleSearch> {
        let name = name.trim().to_lowercase();
        if self.kind() != AccountKind::Bot || name.is_empty() {
            return None;
        }
        let session = self.clone();
        let search = self.runtime.spawn(async move {
            tokio::time::sleep(PAUSE).await;
            let guilds: Vec<GuildId> = {
                let cache = session.cache();
                cache
                    .guilds()
                    .map(|guild| guild.id)
                    .filter(|guild| !cache.knows_everyone_in(*guild))
                    .collect()
            };
            for (index, guild) in guilds.into_iter().enumerate() {
                if index >= AT_ONCE {
                    tokio::time::sleep(PACE).await;
                }
                let command = Command::RequestGuildMembers(RequestGuildMembers {
                    guild_id: guild,
                    query: Some(name.clone()),
                    limit: MOST_MATCHES,
                    presences: false,
                });
                if let Err(error) = session.send_command(command) {
                    debug!(%error, "people not searched");
                    return;
                }
            }
        });
        Some(PeopleSearch(search))
    }
}

#[cfg(test)]
mod tests;
