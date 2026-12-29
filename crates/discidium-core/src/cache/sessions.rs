use discidium_model::PartialPresence;
use discidium_model::gateway::SessionInfo;

use super::*;

pub(super) struct Summary {
    overall: Option<Status>,
    devices: ClientStatus,
}

impl Cache {
    pub fn combined_status(&self) -> Option<Status> {
        self.sessions.as_ref()?.overall
    }

    pub(super) fn session_devices(&self, user: UserId) -> Option<&ClientStatus> {
        let summary = self.sessions.as_ref()?;
        (self.me()?.id == user).then_some(&summary.devices)
    }

    pub(super) fn own_sessions(&mut self, sessions: &[SessionInfo]) {
        let Some(id) = self.me().filter(|me| !me.bot).map(|me| me.id) else {
            return;
        };
        let mut devices = ClientStatus::default();
        let mut overall = None;
        let mut visible = None;
        for session in sessions {
            let status = session.status;
            if session.session_id.as_deref() == Some("all") {
                overall = Some(status);
                continue;
            }
            if !status.active() {
                continue;
            }
            visible = Some(if visible.is_some_and(|current| current != status) {
                Status::Unknown
            } else {
                status
            });
            let Some(info) = &session.client_info else {
                continue;
            };
            let slot = match info.client.as_str() {
                "desktop" => &mut devices.desktop,
                "web" => &mut devices.web,
                "mobile" => &mut devices.mobile,
                "embedded" => &mut devices.embedded,
                _ => continue,
            };
            slot.get_or_insert(status);
        }
        self.sessions = Some(Summary {
            overall,
            devices: devices.clone(),
        });
        self.merge_presence(
            id,
            None,
            &PartialPresence {
                user: None,
                user_id: Some(id),
                guild_id: None,
                status: Some(overall.or(visible).unwrap_or(Status::Offline)),
                client_status: Some(devices),
                activities: None,
            },
        );
    }
}

#[cfg(test)]
mod tests;
