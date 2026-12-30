use discidium_core::SendFailure;
use discidium_core::model::{GuildId, UserId};
use rune::{TextEdit, Tx};

use std::cell::Cell;
use std::collections::BTreeSet;

use super::{ClientScreen, Place, Pressed, Screen, Spot, State, completion};
use crate::emoji::Purpose;
use crate::format::Names;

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

pub enum Origin {
    Pressed(Pressed),
    MemberList(Pressed),
    MessageBox(Cell<Option<[f32; 4]>>),
}

pub struct OpenProfile {
    pub user: UserId,
    pub from: Origin,
    pub menu: bool,
    pub full: Option<ProfileTab>,
    pub message: TextEdit,
    pub delivery: Delivery,
    second: u64,
    waiting_for_picture: bool,
    on_screen: BTreeSet<usize>,
}

impl OpenProfile {
    fn new(user: UserId, from: Origin) -> Self {
        Self {
            user,
            from,
            menu: false,
            full: None,
            message: TextEdit::new(""),
            delivery: Delivery::Idle,
            second: 0,
            waiting_for_picture: false,
            on_screen: BTreeSet::new(),
        }
    }
}

impl State {
    pub fn open_profile(&mut self, user: UserId, from: Pressed) {
        if let Some(client) = self.client_mut() {
            client.show_profile(OpenProfile::new(user, Origin::Pressed(from)));
        }
    }

    pub fn open_member(&mut self, user: UserId, tx: &Tx) {
        if let Some(client) = self.client_mut() {
            let from = Origin::MemberList(Pressed::of(tx));
            client.show_profile(OpenProfile::new(user, from));
        }
    }

    pub fn point_in_message_box(&mut self, at: Option<usize>) {
        if let Some(client) = self.client_mut() {
            client.pointed_text = at;
        }
    }

    pub fn press_mention(&mut self, tag: &str) -> bool {
        let user = completion::inside(tag).and_then(Names::person);
        let (Some(user), Some(client)) = (user, self.client_mut()) else {
            return false;
        };
        let pointed = client.pointed_text;
        let pills = client.composer.pills().filter(|(_, id)| *id == tag);
        let starts =
            pills.map(|(range, _)| (!pointed.is_some_and(|at| range.contains(&at)), range.start));
        let Some((_, start)) = starts.min() else {
            return false;
        };
        client.composer.set_caret(start);
        client.composer.focused = true;
        client.show_profile(OpenProfile::new(user, Origin::MessageBox(Cell::default())));
        true
    }

    pub fn show_full_profile(&mut self, user: UserId, tab: ProfileTab) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.user_card = None;
        match &mut client.profile {
            Some(open) if open.user == user => {
                if open.full != Some(tab) {
                    open.on_screen.clear();
                }
                open.full = Some(tab);
                open.menu = false;
            }
            Some(_) | None => client.show_profile(OpenProfile {
                full: Some(tab),
                ..OpenProfile::new(user, Origin::Pressed(Spot::default().into()))
            }),
        }
    }

    pub fn activity_on_screen(&mut self, index: usize, on_screen: bool, tx: &mut Tx) {
        let Some(open) = self.open_profile_mut() else {
            return;
        };
        if on_screen {
            open.on_screen.insert(index);
            tx.wake_after(std::time::Duration::ZERO);
        } else {
            open.on_screen.remove(&index);
        }
    }

    pub(super) fn profile_picture_ready(&mut self) -> bool {
        let Screen::Client(client) = &mut self.screen else {
            return false;
        };
        let (Some(open), Some(profile)) = (&mut client.profile, &client.snapshot.profile) else {
            return false;
        };
        let waiting = profile.picture.as_deref().is_some_and(|url| {
            !self
                .images
                .get(url)
                .is_some_and(rune::image::Image::is_ready)
        });
        std::mem::replace(&mut open.waiting_for_picture, waiting) && !waiting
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
        if !self.can_submit() {
            return;
        }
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
        if self.online() {
            self.session.load_profile(user, guild);
        }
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
        if let Some((_, nonce)) = failure.pending {
            self.session.discard_unsent(nonce);
        }
    }

    pub(super) fn tick_profile(&mut self, own_game: bool, now: u64, tx: &mut Tx) -> bool {
        let (Some(open), Some(profile)) = (&mut self.profile, &self.snapshot.profile) else {
            return false;
        };
        let active = if profile.own {
            own_game
        } else {
            !profile.playing.is_empty()
        };
        if open.full == Some(ProfileTab::Activity) && !active {
            open.full = Some(ProfileTab::About);
            open.on_screen.clear();
            return true;
        }
        let moves = |index: &usize| {
            if profile.own {
                own_game
            } else {
                let shown = profile.playing.get(*index);
                shown.is_some_and(|playing| playing.moves_at(open.second * 1000))
            }
        };
        if !open.on_screen.iter().any(moves) {
            return false;
        }
        tx.wake_after(std::time::Duration::from_millis(1000 - now % 1000));
        std::mem::replace(&mut open.second, now / 1000) != now / 1000
    }
}
