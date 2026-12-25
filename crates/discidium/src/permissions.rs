use discidium_core::model::Permissions;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    Server,
    Everywhere,
    Text,
    Voice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Named {
    pub bit: Permissions,
    pub label: &'static str,
    pub reach: Reach,
}

const fn named(shift: u8, label: &'static str, reach: Reach) -> Named {
    Named {
        bit: Permissions(1 << shift),
        label,
        reach,
    }
}

pub const PERMISSIONS: [Named; 47] = [
    named(3, "Administrator", Reach::Server),
    named(5, "Manage server", Reach::Server),
    named(7, "View audit log", Reach::Server),
    named(19, "View server insights", Reach::Server),
    named(1, "Kick members", Reach::Server),
    named(2, "Ban members", Reach::Server),
    named(40, "Time out members", Reach::Server),
    named(26, "Change nickname", Reach::Server),
    named(27, "Manage nicknames", Reach::Server),
    named(43, "Create emoji, stickers and sounds", Reach::Server),
    named(30, "Manage emoji, stickers and sounds", Reach::Server),
    named(10, "View channels", Reach::Everywhere),
    named(4, "Manage channels", Reach::Everywhere),
    named(28, "Manage roles and permissions", Reach::Everywhere),
    named(29, "Manage webhooks", Reach::Everywhere),
    named(0, "Create invites", Reach::Everywhere),
    named(44, "Create events", Reach::Everywhere),
    named(33, "Manage events", Reach::Everywhere),
    named(11, "Send messages and create posts", Reach::Text),
    named(38, "Send messages in threads and posts", Reach::Text),
    named(35, "Create public threads", Reach::Text),
    named(36, "Create private threads", Reach::Text),
    named(14, "Embed links", Reach::Text),
    named(15, "Attach files", Reach::Text),
    named(6, "Add reactions", Reach::Text),
    named(18, "Use external emoji", Reach::Text),
    named(37, "Use external stickers", Reach::Text),
    named(17, "Mention @everyone, @here and all roles", Reach::Text),
    named(13, "Manage messages", Reach::Text),
    named(51, "Pin messages", Reach::Text),
    named(52, "Skip slow mode", Reach::Text),
    named(34, "Manage threads and posts", Reach::Text),
    named(16, "Read message history", Reach::Text),
    named(12, "Send text-to-speech messages", Reach::Text),
    named(46, "Send voice messages", Reach::Text),
    named(49, "Create polls", Reach::Text),
    named(31, "Use app commands", Reach::Text),
    named(50, "Use external apps", Reach::Text),
    named(20, "Connect", Reach::Voice),
    named(21, "Speak", Reach::Voice),
    named(9, "Video and screen sharing", Reach::Voice),
    named(25, "Use voice activity", Reach::Voice),
    named(8, "Priority speaker", Reach::Voice),
    named(22, "Mute members", Reach::Voice),
    named(23, "Deafen members", Reach::Voice),
    named(24, "Move members", Reach::Voice),
    named(32, "Ask to speak", Reach::Voice),
];

#[cfg(test)]
mod tests;
