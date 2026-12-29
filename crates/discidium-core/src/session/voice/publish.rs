use discidium_model::{Permissions, StreamKey};
use discidium_voice::VideoFrame;

use super::*;

pub(super) struct Publication {
    camera: Option<CallState>,
    screen: Option<stream::Stream>,
}

impl Call {
    fn publish_key(&self, cache: &Cache) -> Option<StreamKey> {
        let owner = cache.me()?.id;
        let channel = cache.channel(self.state.channel)?;
        if self.state.status != Status::Connected
            || self.session.is_none()
            || self.link.is_none()
            || self.state.guild != channel.guild_id
        {
            return None;
        }
        let allowed = match channel.guild_id {
            None => cache.can_call(channel),
            Some(guild) => {
                let permissions = cache.allowed_in(channel);
                matches!(channel.kind, ChannelKind::Voice | ChannelKind::Stage)
                    && permissions.contains(Permissions::VIEW_CHANNEL)
                    && permissions.contains(Permissions::CONNECT)
                    && permissions.contains(Permissions::STREAM)
                    && cache.voice_state(guild, owner).is_some_and(|state| {
                        state.channel_id == Some(channel.id) && !state.suppress
                    })
            }
        };
        allowed.then_some(StreamKey {
            guild: self.state.guild,
            channel: self.state.channel,
            owner,
        })
    }

    fn stop_camera(&mut self) -> Option<CallState> {
        if !std::mem::take(&mut self.camera) {
            return None;
        }
        if let Some(link) = &self.link {
            link.voice.stop_video();
        }
        Some(self.state.clone())
    }

    pub(super) fn take_publication(&mut self) -> Publication {
        Publication {
            camera: self.stop_camera(),
            screen: self.broadcast.take(),
        }
    }

    fn outgoing(&self, screen: bool) -> Option<&Voice> {
        if self.state.status != Status::Connected {
            return None;
        }
        if screen {
            self.broadcast.as_ref()?.outgoing()
        } else if self.camera {
            Some(&self.link.as_ref()?.voice)
        } else {
            None
        }
    }
}

impl Shared {
    pub(in crate::session) fn with_publisher<T>(
        &self,
        act: impl FnOnce(&mut Call, StreamKey) -> T,
    ) -> Option<T> {
        if !self.kind.capabilities().video {
            return None;
        }
        let cache = self.cache();
        self.with_call(|call| {
            if self.cached_only.load(Ordering::Acquire) {
                return None;
            }
            let call = call.as_mut()?;
            let key = call.publish_key(&cache)?;
            Some(act(call, key))
        })
    }

    pub(super) fn withdraw(&self, publication: Publication) {
        if let Some(state) = publication.camera {
            self.send_voice_state(state.guild, Some(&state), false);
        }
        self.end_broadcast(publication.screen);
    }

    pub(in crate::session) fn stop_publishing(&self) {
        let publication = self.with_call(|call| call.as_mut().map(Call::take_publication));
        if let Some(publication) = publication
            && (publication.camera.is_some() || publication.screen.is_some())
        {
            self.withdraw(publication);
            self.publish(&ClientEvent::CallChanged);
        }
    }

    pub(super) fn check_publication(&self, event: &Event) {
        if matches!(
            event,
            Event::VoiceStateUpdate(_)
                | Event::VoiceServerUpdate(_)
                | Event::ChannelUpdate(_)
                | Event::ChannelDelete(_)
                | Event::GuildCreate(_)
                | Event::GuildUpdate(_)
                | Event::GuildDelete { .. }
                | Event::GuildRoleUpdate(_)
                | Event::GuildRoleDelete(_)
                | Event::GuildMemberUpdate(_)
                | Event::GuildMemberRemove(_)
                | Event::RelationshipAdd(_)
        ) && self.with_call(|call| {
            call.as_ref()
                .is_some_and(|call| call.camera || call.broadcast.is_some())
        }) && self.with_publisher(|_, _| ()).is_none()
        {
            self.stop_publishing();
        }
    }
}

impl Session {
    pub fn can_publish_video(&self) -> bool {
        self.shared.with_publisher(|_, _| ()).is_some()
    }

    pub fn camera_enabled(&self) -> bool {
        self.shared
            .with_call(|call| call.as_ref().is_some_and(|call| call.camera))
    }

    pub fn set_camera(&self, enabled: bool) -> bool {
        let state = if enabled {
            let Some(state) = self.shared.with_publisher(|call, _| {
                (!std::mem::replace(&mut call.camera, true)).then(|| call.state.clone())
            }) else {
                return false;
            };
            state
        } else {
            self.shared.with_call(|call| call.as_mut()?.stop_camera())
        };
        let Some(state) = state else {
            return true;
        };
        let sent = self
            .shared
            .send_voice_state(state.guild, Some(&state), enabled);
        if !sent && enabled {
            self.shared.with_call(|call| call.as_mut()?.stop_camera());
        }
        self.shared.publish(&ClientEvent::CallChanged);
        sent
    }

    pub fn video_available(&self, screen: bool) -> bool {
        self.shared.with_call(|call| {
            call.as_ref()
                .and_then(|call| call.outgoing(screen))
                .is_some_and(Voice::video_available)
        })
    }

    pub fn send_video(&self, screen: bool, frame: VideoFrame) -> bool {
        self.shared.with_call(|call| {
            call.as_ref()
                .and_then(|call| call.outgoing(screen))
                .is_some_and(|voice| voice.send_video(frame))
        })
    }

    pub fn send_stream_audio(&self, frame: Frame) -> bool {
        self.shared.with_call(|call| {
            call.as_ref()
                .and_then(|call| call.outgoing(true))
                .is_some_and(|voice| voice.sender().send(frame).is_ok())
        })
    }
}
