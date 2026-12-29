use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use discidium_core::http::{CheckMethod, MemberChange, NewInvite, ServerRequest};
use discidium_core::model::{ChannelId, GuildId, Invite, RoleId, UserId};
use discidium_core::{ActionId, CaptchaSolver, CheckRequest, Listing, ServerEvent, SessionId};
use rune::{TextEdit, Tx};

use super::channels::{ChannelEditor, ChannelTab, NewChannelDialog};
use super::guilds::{DeleteServerDialog, NewServerDialog, RoleEditor, ServerEditor};
use super::password_login::focused;
use super::posts::PostDialog;
use super::{ClientScreen, Confirm, ContextTarget, Inbox, Place, Screen, Spot, State, unix_ms};

const DAY: u32 = 24 * 60 * 60;
const FIRST_INVITE: NewInvite = NewInvite {
    max_age: 7 * DAY,
    max_uses: 0,
    temporary: false,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    InviteSearch,
    Reason,
    Nickname,
    CheckCode,
    BanSearch,
    NewName,
    ChannelName,
    ChannelTopic,
    TargetSearch,
    ServerName,
    RoleName,
    RoleColor,
    PostTitle,
    PostBody,
}

pub struct InviteDialog {
    pub guild: GuildId,
    pub channel: ChannelId,
    pub wanted: NewInvite,
    pub made: NewInvite,
    pub invite: Option<Invite>,
    pub search: TextEdit,
    pub sending: Vec<(ActionId, UserId)>,
    pub sent: BTreeSet<UserId>,
    location: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberTask {
    Kick,
    Ban,
    TimeOut,
    Nickname,
    Roles,
    Move,
}

pub struct MemberDialog {
    pub guild: GuildId,
    pub user: UserId,
    pub task: MemberTask,
    pub reason: TextEdit,
    pub nickname: TextEdit,
    pub delete_seconds: u32,
    pub seconds: u32,
}

pub enum Dialog {
    Invite(Box<InviteDialog>),
    Member(Box<MemberDialog>),
    NewChannel(Box<NewChannelDialog>),
    NewServer(Box<NewServerDialog>),
    DeleteServer(Box<DeleteServerDialog>),
    Post(Box<PostDialog>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerTab {
    Overview,
    Roles,
    Invites,
    Bans,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Server(GuildId, ServerTab),
    Channel(ChannelId, ChannelTab),
}

pub struct CheckDialog {
    pub request: CheckRequest,
    pub method: Option<CheckMethod>,
    pub code: TextEdit,
    pub phone: Option<String>,
    pub error: Option<String>,
    pub busy: bool,
}

#[derive(Default)]
pub struct Manage {
    pub dialog: Option<Dialog>,
    pub page: Option<Page>,
    pub check: Option<CheckDialog>,
    pub busy: Option<ActionId>,
    pub error: Option<String>,
    pub ban_search: TextEdit,
    pub editor: Option<ChannelEditor>,
    pub server: Option<ServerEditor>,
    pub role: Option<RoleEditor>,
    pub(super) role_drafts: BTreeMap<(GuildId, RoleId), super::guilds::RoleDraft>,
    pub role_drop: Option<(RoleId, RoleId)>,
    pub(super) arriving: Option<GuildId>,
    pub drop_on: Option<ChannelId>,
    pub(super) unposted: BTreeMap<ChannelId, Box<PostDialog>>,
    pub captcha: Option<CaptchaPage>,
}

pub struct CaptchaPage {
    url: String,
    opened: bool,
}

impl Manage {
    pub(super) fn open(&mut self, dialog: Dialog) {
        self.dialog = Some(dialog);
        self.busy = None;
        self.error = None;
    }

    pub(super) fn close(&mut self) {
        if let Some(Dialog::Post(post)) = self.dialog.take()
            && post.is_written()
        {
            self.unposted.insert(post.forum, post);
        }
        self.busy = None;
        self.error = None;
    }

    pub const fn invite(&self) -> Option<&InviteDialog> {
        if let Some(Dialog::Invite(dialog)) = &self.dialog {
            Some(dialog)
        } else {
            None
        }
    }

    const fn invite_mut(&mut self) -> Option<&mut InviteDialog> {
        if let Some(Dialog::Invite(dialog)) = &mut self.dialog {
            Some(dialog)
        } else {
            None
        }
    }

    pub(super) fn post_mut(&mut self) -> Option<&mut PostDialog> {
        if let Some(Dialog::Post(dialog)) = &mut self.dialog {
            Some(dialog)
        } else {
            None
        }
    }

    const fn member_mut(&mut self) -> Option<&mut MemberDialog> {
        if let Some(Dialog::Member(dialog)) = &mut self.dialog {
            Some(dialog)
        } else {
            None
        }
    }

    fn field(&mut self, field: Field) -> Option<&mut TextEdit> {
        match field {
            Field::InviteSearch => Some(&mut self.invite_mut()?.search),
            Field::Reason => Some(&mut self.member_mut()?.reason),
            Field::Nickname => Some(&mut self.member_mut()?.nickname),
            Field::CheckCode => Some(&mut self.check.as_mut()?.code),
            Field::BanSearch => Some(&mut self.ban_search),
            Field::NewName => {
                if let Some(Dialog::NewChannel(dialog)) = &mut self.dialog {
                    Some(&mut dialog.name)
                } else {
                    None
                }
            }
            Field::ServerName => match &mut self.dialog {
                Some(Dialog::NewServer(dialog)) => Some(&mut dialog.name),
                Some(Dialog::DeleteServer(dialog)) => Some(&mut dialog.typed),
                Some(
                    Dialog::Invite(_) | Dialog::Member(_) | Dialog::NewChannel(_) | Dialog::Post(_),
                )
                | None => Some(&mut self.server.as_mut()?.name),
            },
            Field::PostTitle => Some(&mut self.post_mut()?.title),
            Field::PostBody => Some(&mut self.post_mut()?.body),
            Field::RoleName => Some(&mut self.role.as_mut()?.name),
            Field::RoleColor => Some(&mut self.role.as_mut()?.color),
            Field::ChannelName => Some(&mut self.editor.as_mut()?.name),
            Field::ChannelTopic => Some(&mut self.editor.as_mut()?.topic),
            Field::TargetSearch => Some(&mut self.editor.as_mut()?.search),
        }
    }
}

pub(super) fn written(field: &TextEdit) -> Option<String> {
    let text = field.text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn time_after(seconds: u32) -> Option<String> {
    let at = unix_ms() + u64::from(seconds) * 1000;
    let at = jiff::Timestamp::from_millisecond(i64::try_from(at).ok()?).ok()?;
    Some(at.to_string())
}

impl ClientScreen {
    pub(super) fn close_manage_layer(&mut self) -> bool {
        if let Some(check) = self.manage.check.take() {
            self.session.cancel_check(check.request.id);
            return true;
        }
        if self.manage.dialog.is_some() {
            self.manage.close();
            return true;
        }
        self.manage.page.take().is_some()
    }

    pub(super) fn keep_lists(&mut self) {
        let Some(Page::Server(guild, tab)) = self.manage.page else {
            return;
        };
        let cache = self.session.cache();
        if cache.guild(guild).is_none() {
            drop(cache);
            self.manage.page = None;
            return;
        }
        let missing = match tab {
            ServerTab::Overview | ServerTab::Roles => false,
            ServerTab::Invites => cache.invites(guild).is_none(),
            ServerTab::Bans => cache.bans(guild).is_none(),
        };
        drop(cache);
        if missing {
            self.load_tab(guild, tab);
        }
    }

    fn load_tab(&self, guild: GuildId, tab: ServerTab) {
        if !self.online() {
            return;
        }
        match tab {
            ServerTab::Overview | ServerTab::Roles => {}
            ServerTab::Invites => self.session.load_invites(guild),
            ServerTab::Bans => self.session.load_bans(guild, None),
        }
    }

    fn can_manage(&mut self) -> bool {
        if self.online() {
            return true;
        }
        let problem = Some(discidium_core::Error::Offline.to_string());
        if let Some(check) = &mut self.manage.check {
            check.error = problem;
        } else if self.manage.dialog.is_some() || self.manage.page.is_some() {
            self.manage.error = problem;
        } else {
            self.notice = problem;
        }
        false
    }

    pub(super) fn run(&mut self, request: ServerRequest, reason: Option<String>) {
        if !self.can_manage() {
            return;
        }
        self.manage.error = None;
        self.manage.busy = Some(self.session.manage(request, reason));
    }

    fn make_invite(&mut self) {
        let Some(dialog) = self.manage.invite_mut() else {
            return;
        };
        dialog.made = dialog.wanted;
        dialog.invite = None;
        let request = ServerRequest::CreateInvite {
            channel: dialog.channel,
            invite: dialog.wanted,
            location: dialog.location,
        };
        self.run(request, None);
    }

    pub(super) fn server_event(&mut self, event: &ServerEvent) {
        match event {
            ServerEvent::InviteReady { id, invite } => {
                if self.manage.busy == Some(*id)
                    && let Some(dialog) = self.manage.invite_mut()
                {
                    dialog.invite = Some(invite.as_ref().clone());
                }
            }
            ServerEvent::Finished { id, action, result } => self.finished(*id, action, result),
            ServerEvent::ServerReady { guild } => self.manage.arriving = Some(*guild),
            ServerEvent::RoleReady { guild, role } => self.edit_role(*guild, *role),
            ServerEvent::CheckNeeded(request) => {
                self.manage.check = Some(CheckDialog {
                    method: request.check.methods.first().copied(),
                    request: request.clone(),
                    code: code_field(request.check.methods.first().copied()),
                    phone: None,
                    error: None,
                    busy: false,
                });
            }
            ServerEvent::CheckTexted { phone } => {
                if let Some(check) = &mut self.manage.check {
                    check.busy = false;
                    check.phone = Some(phone.clone());
                }
            }
            ServerEvent::CheckFailed { error } => {
                if let Some(check) = &mut self.manage.check {
                    check.busy = false;
                    check.error = Some(error.clone());
                }
            }
            ServerEvent::CheckPassed => self.manage.check = None,
            ServerEvent::ListFailed => self.manage.captcha = None,
        }
    }

    fn finished(&mut self, id: ActionId, action: &str, result: &Result<(), String>) {
        self.manage.captcha = None;
        self.manage.check.take_if(|check| check.request.id == id);
        if let Some(dialog) = self.manage.invite_mut()
            && let Some(index) = dialog
                .sending
                .iter()
                .position(|(sending, _)| *sending == id)
        {
            let (_, user) = dialog.sending.remove(index);
            match result {
                Ok(()) => {
                    dialog.sent.insert(user);
                }
                Err(error) => self.manage.error = Some(format!("Couldn't {action}: {error}")),
            }
            return;
        }
        let ours = self.manage.busy.take_if(|busy| *busy == id).is_some();
        match result {
            Ok(()) if ours && self.manage.invite().is_none() => {
                if self.manage.dialog.is_none() {
                    self.server_saved();
                } else if self.manage.post_mut().is_some() {
                    self.manage.dialog = None;
                }
                self.manage.close();
            }
            Ok(()) => {}
            Err(error) => {
                let problem = format!("Couldn't {action}: {error}");
                if self.manage.dialog.is_some() || self.manage.page.is_some() {
                    self.manage.error = Some(problem);
                } else {
                    self.notice = Some(problem);
                }
            }
        }
    }
}

fn code_field(method: Option<CheckMethod>) -> TextEdit {
    let edit = TextEdit::new("");
    focused(if method == Some(CheckMethod::Password) {
        edit.secure()
    } else {
        edit
    })
}

impl State {
    fn managing_client(&mut self) -> Option<&mut ClientScreen> {
        let client = self.client_mut()?;
        client.can_manage().then_some(client)
    }

    pub(super) fn server_captcha_solver(&self, session: Arc<OnceLock<SessionId>>) -> CaptchaSolver {
        let inbox = self.inbox_tx.clone();
        let wake = Arc::clone(&self.backend.wake);
        Arc::new(move |challenge| {
            let session = session.get().copied();
            let inbox = inbox.clone();
            let wake = Arc::clone(&wake);
            Box::pin(crate::captcha::solve(challenge, move |url| {
                if let Some(session) = session
                    && inbox.send(Inbox::ServerCaptcha { session, url }).is_ok()
                {
                    wake();
                }
            }))
        })
    }

    pub fn manage_field(&mut self, field: Field) -> &mut TextEdit {
        let found = match &mut self.screen {
            Screen::Client(client) => client.manage.field(field),
            Screen::Starting | Screen::Login(_) => None,
        };
        found.unwrap_or(&mut self.scratch)
    }

    pub(super) fn server_captcha(&mut self, url: String) {
        if let Some(client) = self.client_mut() {
            client.manage.captcha = Some(CaptchaPage { url, opened: false });
        }
    }

    pub(super) fn open_server_captcha(&mut self, tx: &mut Tx) {
        let Some(page) = self
            .client_mut()
            .and_then(|client| client.manage.captcha.as_mut())
            .filter(|page| !page.opened)
        else {
            return;
        };
        page.opened = true;
        if let Err(error) = tx.open_url(&page.url) {
            self.notify_problem(format!("Couldn't open your browser: {error}."));
        }
    }

    pub fn reopen_server_captcha(&mut self) {
        if let Some(page) = self
            .client_mut()
            .and_then(|client| client.manage.captcha.as_mut())
        {
            page.opened = false;
        }
    }

    pub fn close_dialog(&mut self) {
        if let Some(client) = self.client_mut() {
            client.manage.close();
        }
    }

    pub fn invite_people(&mut self, guild: GuildId, channel: Option<ChannelId>) {
        let Some(client) = self.managing_client() else {
            return;
        };
        client.context = None;
        let place = client
            .session
            .cache()
            .invite_channel(guild, channel.or(client.channel));
        let Some(place) = place else {
            client.notice = Some("You can't make invites here.".to_owned());
            return;
        };
        client.manage.open(Dialog::Invite(Box::new(InviteDialog {
            guild,
            channel: place,
            wanted: FIRST_INVITE,
            made: FIRST_INVITE,
            invite: None,
            search: TextEdit::new(""),
            sending: Vec::new(),
            sent: BTreeSet::new(),
            location: if channel.is_some() {
                "Context Menu"
            } else {
                "Guild Header"
            },
        })));
        client.make_invite();
    }

    pub fn change_invite(&mut self, change: impl FnOnce(&mut NewInvite)) {
        if let Some(dialog) = self
            .client_mut()
            .and_then(|client| client.manage.invite_mut())
        {
            change(&mut dialog.wanted);
        }
    }

    pub fn renew_invite(&mut self) {
        if let Some(client) = self.managing_client() {
            client.make_invite();
        }
    }

    pub fn send_invite(&mut self, user: UserId) {
        let Some(client) = self.managing_client() else {
            return;
        };
        let session = client.session.clone();
        let Some(dialog) = client.manage.invite_mut() else {
            return;
        };
        if dialog.sent.contains(&user) || dialog.sending.iter().any(|(_, to)| *to == user) {
            return;
        }
        let Some(link) = dialog.invite.as_ref().map(Invite::link) else {
            return;
        };
        dialog
            .sending
            .push((session.send_to_person(user, link), user));
        client.manage.error = None;
    }

    pub fn open_server(&mut self, guild: GuildId, tab: ServerTab) {
        if let Some(client) = self.client_mut() {
            client.context = None;
            client.manage.page = Some(Page::Server(guild, tab));
            client.manage.error = None;
            client.manage.ban_search.clear();
            client.open_editor(guild, tab);
            let shown = match tab {
                ServerTab::Overview | ServerTab::Roles => true,
                ServerTab::Invites => {
                    matches!(
                        client.session.cache().invites(guild),
                        Some(Listing::Loading)
                    )
                }
                ServerTab::Bans => {
                    matches!(client.session.cache().bans(guild), Some(Listing::Loading))
                }
            };
            if !shown {
                client.load_tab(guild, tab);
            }
        }
    }

    pub(super) fn show_new_server(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(guild) = client.manage.arriving else {
            return;
        };
        if client.session.cache().guild(guild).is_some() {
            client.manage.arriving = None;
            self.select_guild(guild);
        }
    }

    pub fn delete_role(&mut self, guild: GuildId, role: RoleId) {
        if let Some(client) = self.client_mut() {
            client.confirm = Some(Confirm::DeleteRole(guild, role));
        }
    }

    pub fn close_page(&mut self) {
        if let Some(client) = self.client_mut() {
            client.manage.page = None;
        }
    }

    pub fn revoke_invite(&mut self, guild: GuildId, code: String) {
        self.act(ServerRequest::RevokeInvite { guild, code });
    }

    pub fn unban(&mut self, guild: GuildId, user: UserId) {
        self.act(ServerRequest::Unban { guild, user });
    }

    pub fn more_bans(&mut self, guild: GuildId) {
        if let Some(client) = self.managing_client() {
            let last = match client.session.cache().bans(guild) {
                Some(Listing::Ready(bans)) => bans.people.keys().next_back().copied(),
                Some(Listing::Loading | Listing::Failed(_)) | None => None,
            };
            client.session.load_bans(guild, last);
        }
    }

    fn act(&mut self, request: ServerRequest) {
        if let Some(client) = self.managing_client() {
            client.context = None;
            client.manage.error = None;
            client.session.manage(request, None);
        }
    }

    pub fn open_member_menu(&mut self, user: UserId, spot: Spot) {
        if let Some(client) = self.client_mut() {
            client.hide_profile();
            client.menu = None;
            client.refresh();
        }
        self.open_context(ContextTarget::Member(user), spot);
    }

    pub fn open_member_task(&mut self, guild: GuildId, user: UserId, task: MemberTask) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.context = None;
        client.hide_profile();
        let nickname = client
            .session
            .cache()
            .nickname(guild, user)
            .unwrap_or_default()
            .to_owned();
        let mut nickname = TextEdit::new(nickname);
        nickname.focused = task == MemberTask::Nickname;
        let mut reason = TextEdit::new("");
        reason.focused = matches!(
            task,
            MemberTask::Kick | MemberTask::Ban | MemberTask::TimeOut
        );
        client.manage.open(Dialog::Member(Box::new(MemberDialog {
            guild,
            user,
            task,
            reason,
            nickname,
            delete_seconds: 0,
            seconds: 60,
        })));
        client.refresh();
    }

    pub fn change_member_task(&mut self, change: impl FnOnce(&mut MemberDialog)) {
        if let Some(dialog) = self
            .client_mut()
            .and_then(|client| client.manage.member_mut())
        {
            change(dialog);
        }
    }

    pub fn submit_member_task(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if client.manage.busy.is_some() {
            return;
        }
        let me = client.session.cache().me().map(|me| me.id);
        let Some(dialog) = client.manage.member_mut() else {
            return;
        };
        let (guild, user) = (dialog.guild, dialog.user);
        let reason = written(&dialog.reason);
        let request = match dialog.task {
            MemberTask::Kick => ServerRequest::Kick { guild, user },
            MemberTask::Ban => ServerRequest::Ban {
                guild,
                user,
                delete_seconds: dialog.delete_seconds,
            },
            MemberTask::TimeOut => ServerRequest::ChangeMember {
                guild,
                user,
                change: MemberChange::TimeOut(time_after(dialog.seconds)),
            },
            MemberTask::Nickname => {
                let nick = written(&dialog.nickname);
                if me == Some(user) {
                    ServerRequest::ChangeOwnNickname { guild, nick }
                } else {
                    ServerRequest::ChangeMember {
                        guild,
                        user,
                        change: MemberChange::Nickname(nick),
                    }
                }
            }
            MemberTask::Roles | MemberTask::Move => {
                client.manage.close();
                return;
            }
        };
        client.run(request, reason);
    }

    pub fn set_member_role(&mut self, role: RoleId, given: bool) {
        let Some(client) = self.managing_client() else {
            return;
        };
        let Some(dialog) = client.manage.member_mut() else {
            return;
        };
        let request = ServerRequest::SetRole {
            guild: dialog.guild,
            user: dialog.user,
            role,
            given,
        };
        client.manage.error = None;
        client.session.manage(request, None);
    }

    pub fn change_member(&mut self, user: UserId, change: MemberChange) {
        let Some(Place::Guild(guild)) = self.client().map(|client| client.place) else {
            return;
        };
        self.act(ServerRequest::ChangeMember {
            guild,
            user,
            change,
        });
    }

    pub fn move_member(&mut self, channel: ChannelId) {
        let Some(user) = self
            .client_mut()
            .and_then(|client| client.manage.member_mut())
            .map(|dialog| dialog.user)
        else {
            return;
        };
        self.close_dialog();
        self.change_member(user, MemberChange::Move(Some(channel)));
    }

    pub fn use_check(&mut self, method: CheckMethod) {
        if let Some(check) = self
            .client_mut()
            .and_then(|client| client.manage.check.as_mut())
        {
            check.method = Some(method);
            check.error = None;
            check.code = code_field(Some(method));
        }
    }

    pub fn submit_check(&mut self) {
        let Some(client) = self.managing_client() else {
            return;
        };
        let Some(check) = client.manage.check.as_mut() else {
            return;
        };
        let (Some(method), false) = (check.method, check.busy) else {
            return;
        };
        let code: String = if method == CheckMethod::Password {
            check.code.text.clone()
        } else {
            check
                .code
                .text
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .collect()
        };
        if code.is_empty() {
            check.error = Some("Enter the code first.".to_owned());
            return;
        }
        check.busy = true;
        check.error = None;
        client.session.answer_check(method, code);
    }

    pub fn text_check_code(&mut self) {
        if let Some(client) = self.managing_client()
            && let Some(check) = client.manage.check.as_mut()
        {
            check.error = None;
            client.session.text_check_code();
        }
    }

    pub fn cancel_check(&mut self) {
        if let Some(client) = self.client_mut()
            && let Some(check) = client.manage.check.take()
        {
            client.session.cancel_check(check.request.id);
        }
    }
}
