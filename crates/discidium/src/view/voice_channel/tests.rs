use discidium_core::model::UserId;

use super::*;

fn people(names: &[&str]) -> Vec<VoiceUser> {
    let named = |(id, name): (u64, &&str)| VoiceUser {
        id: UserId::new(id),
        name: (*name).to_owned(),
        initials: String::new(),
        avatar: None,
        portrait: None,
        muted: false,
        deafened: false,
        streaming: false,
        camera: false,
    };
    (1..).zip(names).map(named).collect()
}

#[test]
fn says_who_is_in_a_voice_channel() {
    let said = |names: &[&str]| who(&people(names));
    assert_eq!(said(&[]), "No one is currently in voice");
    assert_eq!(said(&["Ada"]), "Ada is currently in voice");
    assert_eq!(
        said(&["Ada", "Grace"]),
        "Ada and Grace are currently in voice"
    );
    assert_eq!(
        said(&["Ada", "Grace", "Linus"]),
        "Ada, Grace and Linus are currently in voice"
    );
    assert_eq!(
        said(&["Ada", "Grace", "Linus", "Ken"]),
        "Ada, Grace and 2 others are currently in voice"
    );
}
