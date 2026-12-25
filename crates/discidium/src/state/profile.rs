use discidium_core::SendFailure;
use discidium_core::model::{GuildId, UserId};
use rune::{TextEdit, Tx};

use super::{ClientScreen, Place, Screen, Spot, State, unix_ms};
use crate::emoji::Purpose;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileTab {
    About,
    Activity,
    Friends,
    Servers,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Delivery {
    #[default]
    Idle,
    Sending,
    Sent,
    Failed(String),
}

pub struct OpenProfile {
    pub user: UserId,
    pub member_row: Option<f32>,
    pub menu: bool,
    pub full: Option<ProfileTab>,
    pub message: TextEdit,
    pub delivery: Delivery,
    second: u64,
}

impl OpenProfile {
    fn new(user: UserId) -> Self {
        Self {
            user,
            member_row: None,
            menu: false,
            full: None,
            message: TextEdit::new(""),
            delivery: Delivery::Idle,
            second: 0,
        }
    }
}

impl State {
    pub fn open_profile(&mut self, user: UserId, spot: Spot) {
        if let Some(client) = self.client_mut() {
            client.spot = spot;
            client.show_profile(OpenProfile::new(user));
        }
    }

    pub fn open_member(&mut self, user: UserId, tx: &Tx) {
        let spot = Spot::of(tx);
        let into_row = tx.press_point().map_or(0.0, |point| point.y);
        if let Some(client) = self.client_mut() {
            client.spot = spot;
            client.show_profile(OpenProfile {
                member_row: Some(spot.y - into_row),
                ..OpenProfile::new(user)
            });
        }
    }

    pub fn show_full_profile(&mut self, user: UserId, tab: ProfileTab) {
        let Some(client) = self.client_mut() else {
            return;
        };
        match &mut client.profile {
            Some(open) if open.user == user => {
                open.full = Some(tab);
                open.menu = false;
            }
            Some(_) | None => client.show_profile(OpenProfile {
                full: Some(tab),
                ..OpenProfile::new(user)
            }),
        }
    }

    pub fn close_profile(&mut self) {
        if let Some(client) = self.client_mut() {
            client.hide_profile();
            client.refresh();
        }
    }

    pub fn toggle_profile_menu(&mut self) {
        if let Some(open) = self.open_profile_mut() {
            open.menu = !open.menu;
        }
    }

    pub fn close_profile_menu(&mut self) {
        if let Some(open) = self.open_profile_mut() {
            open.menu = false;
        }
    }

    pub fn visit_server(&mut self, guild: GuildId) {
        self.close_profile();
        self.select_guild(guild);
    }

    pub fn profile_message(&mut self) -> &mut TextEdit {
        match &mut self.screen {
            Screen::Client(client) => match &mut client.profile {
                Some(open) => &mut open.message,
                None => &mut self.scratch,
            },
            Screen::Starting | Screen::Login(_) => &mut self.scratch,
        }
    }

    pub fn pick_profile_emoji(&mut self) {
        let habits = self.settings.picker.clone();
        if let Some(client) = self.client_mut() {
            client.open_emoji(Purpose::Profile, habits);
            client.session.load_emoji_uses();
        }
    }

    pub fn send_from_profile(&mut self) {
        let Some(open) = self.client().and_then(|client| client.profile.as_ref()) else {
            return;
        };
        if open.delivery == Delivery::Sending {
            return;
        }
        let content = self.written(&open.message, None);
        if content.is_empty() {
            return;
        }
        let Some(client) = self.client_mut() else {
            return;
        };
        let excess = client.characters_over(&content);
        let Some(open) = &mut client.profile else {
            return;
        };
        if excess > 0 {
            open.delivery =
                Delivery::Failed(format!("That message is {excess} characters too long."));
            return;
        }
        open.message.clear();
        open.delivery = Delivery::Sending;
        client.session.message_person(open.user, content);
    }

    fn open_profile_mut(&mut self) -> Option<&mut OpenProfile> {
        self.client_mut()?.profile.as_mut()
    }
}

impl ClientScreen {
    fn show_profile(&mut self, open: OpenProfile) {
        let user = open.user;
        self.open_note(user);
        self.profile = Some(open);
        self.context = None;
        self.menu = None;
        let guild = match self.place {
            Place::Guild(guild) => Some(guild),
            Place::Home => None,
        };
        self.session.load_profile(user, guild);
        self.refresh();
    }

    pub(super) fn hide_profile(&mut self) -> bool {
        self.close_note();
        self.profile.take().is_some()
    }

    pub(super) fn dismiss_profile(&mut self) -> bool {
        let Some(open) = &mut self.profile else {
            return false;
        };
        if !std::mem::take(&mut open.menu) {
            self.hide_profile();
            self.refresh();
        }
        true
    }

    pub(super) fn person_messaged(
        &mut self,
        user: UserId,
        content: &str,
        failure: Option<&SendFailure>,
    ) {
        let Some(open) = self.profile.as_mut().filter(|open| open.user == user) else {
            if let Some(failure) = failure {
                self.notice = Some(format!("Couldn't send the message: {}", failure.error));
            }
            return;
        };
        let Some(failure) = failure else {
            open.delivery = Delivery::Sent;
            return;
        };
        open.delivery = Delivery::Failed(format!("Couldn't send: {}", failure.error));
        if !open.message.text.is_empty() {
            return;
        }
        open.message.insert(content);
        if let Some((channel, nonce)) = failure.pending {
            self.session.discard_failed(channel, nonce);
        }
    }

    pub(super) fn tick_profile(&mut self, own_game: bool, tx: &mut Tx) -> bool {
        let timed = self.snapshot.profile.as_ref().is_some_and(|profile| {
            (profile.own && own_game) || profile.playing.iter().any(|item| item.since_ms.is_some())
        });
        let Some(open) = self.profile.as_mut().filter(|_| timed) else {
            return false;
        };
        let now = unix_ms();
        tx.wake_after(std::time::Duration::from_millis(1000 - now % 1000));
        std::mem::replace(&mut open.second, now / 1000) != now / 1000
    }
}
