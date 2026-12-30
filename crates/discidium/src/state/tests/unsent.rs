use discidium_audio::{AudioEvent, Recording as Recorded};
use discidium_core::http::Endpoint;
use discidium_core::{Answer, FileSource, Middleware};

use super::*;
use crate::snapshot::{Delivery, MessageItem};

const GENERAL: ChannelId = ChannelId::new(2101);
const RANDOM: ChannelId = ChannelId::new(2102);
const MESSAGES: &str = "/channels/2101/messages";

fn general_in(dir: &tempfile::TempDir) -> Harness {
    let folder = Some(dir.path().to_owned());
    let mut h = Harness::build_in(Recording::demo(), None, folder);
    general(&mut h);
    h
}

fn general(h: &mut Harness) {
    h.frames_until(connected);
    h.click("guild-2000");
    h.change(|state| state.select_channel(GENERAL));
    h.frames_until(|rt| {
        rt.find("msg-3005").is_some() && rt.state.client().unwrap().keeping.seen.is_some()
    });
}

fn client(h: &Harness) -> &ClientScreen {
    h.state().client().unwrap()
}

fn list(dir: &tempfile::TempDir) -> std::path::PathBuf {
    dir.path().join("unsent/1000/unsent.json")
}

fn write(h: &mut Harness, text: &str) {
    h.change(|state| state.composer_field().insert(text));
}

fn bytes(source: &FileSource) -> Vec<u8> {
    match source {
        FileSource::Disk(path) => std::fs::read(path).unwrap(),
        FileSource::Memory { bytes, .. } => bytes.to_vec(),
    }
}

fn refuse(h: &Harness) {
    let fake = h.state().backend.replay.as_ref().unwrap();
    let refusal = json!({"message": "Missing Permissions", "code": 50013});
    fake.respond("POST", MESSAGES, 403, refusal);
    fake.respond(
        "POST",
        MESSAGES,
        200,
        json!({
            "id": "9999", "channel_id": "2101", "content": "look at this",
            "author": {"id": "1000", "username": "you"},
            "timestamp": "2026-12-01T00:00:00.000000+00:00",
        }),
    );
}

fn failed(rt: &Runtime<State>) -> Option<&MessageItem> {
    let channel = rt.state.client()?.snapshot.channel.as_ref()?;
    let mut messages = channel.messages.iter();
    messages.find(|message| matches!(message.delivery, Delivery::Failed(_)))
}

#[test]
fn drafts_come_back_after_a_restart_as_they_were() {
    let dir = tempfile::tempdir().unwrap();
    let notes = dir.path().join("notes.txt");
    let gone = dir.path().join("gone.txt");
    std::fs::write(&notes, "notes").unwrap();
    std::fs::write(&gone, "gone").unwrap();
    let mut h = general_in(&dir);
    write(&mut h, "first line\nfor ");
    h.change(|state| {
        let composer = state.composer_field();
        let end = composer.text.len();
        composer.replace_with_pill(end..end, "<@1001>", "@Ada");
        composer.insert(" and <:tada:1>");
        state.reply_to(MessageId::new(3005));
        state.toggle_reply_ping();
        state.stage(vec![notes.clone(), gone.clone()]);
        state.stage_image(vec![1, 2, 3]);
    });
    let ids: Vec<u64> = client(&h).files.iter().map(|file| file.id).collect();
    h.change(|state| state.toggle_spoiler(ids[0]));
    h.change(|state| state.toggle_file_name(ids[2]));
    let hidden = client(&h).files[2].name.clone();
    let draft = client(&h).draft.clone();
    h.change(|state| state.select_channel(RANDOM));
    write(&mut h, "elsewhere");
    std::fs::remove_file(gone).unwrap();

    let mut h = h.restart();
    general(&mut h);
    h.frames_until(|rt| !rt.state.client().unwrap().composer.text.is_empty());
    let here = client(&h);
    assert_eq!(here.composer.text, "first line\nfor @Ada and <:tada:1>");
    let pills: Vec<_> = here.composer.pills().collect();
    assert_eq!(pills, [(15..19, "<@1001>")]);
    assert_eq!(here.draft, draft);
    assert!(matches!(draft, Draft::Reply { ping: false, .. }));
    let files: Vec<_> = here
        .files
        .iter()
        .map(|file| (file.name.as_str(), file.spoiler, bytes(&file.source)))
        .collect();
    assert_eq!(
        files,
        [
            ("notes.txt", true, b"notes".to_vec()),
            (hidden.as_str(), false, vec![1, 2, 3]),
        ]
    );
    assert!(here.files[1].is_hidden() && here.files[1].preview.is_some());
    h.change(|state| state.select_channel(RANDOM));
    assert_eq!(client(&h).composer.text, "elsewhere");
}

#[test]
fn a_crash_loses_nothing_older_than_a_moment() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = general_in(&dir);
    write(&mut h, "half a thought");
    h.change(|state| state.stage_image(vec![1, 2, 3]));
    h.rt.frame(0.0);
    assert!(!list(&dir).exists());
    h.frames_until(|_| list(&dir).exists());
    #[cfg(unix)]
    for entry in std::fs::read_dir(list(&dir).parent().unwrap()).unwrap() {
        use std::os::unix::fs::PermissionsExt;
        let mode = entry.unwrap().metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let mut later = general_in(&dir);
    later.frames_until(|rt| !rt.state.client().unwrap().composer.text.is_empty());
    assert_eq!(client(&later).composer.text, "half a thought");
    assert_eq!(bytes(&client(&later).files[0].source), [1, 2, 3]);
}

#[test]
fn nothing_is_kept_once_the_box_is_empty_or_the_message_is_sent() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = general_in(&dir);
    write(&mut h, "half a thought");
    h.frames_until(|_| list(&dir).exists());
    h.change(|state| state.composer_field().clear());
    h.frames_until(|_| !list(&dir).exists());

    h.change(|state| state.stage_image(vec![1, 2, 3]));
    h.frames_until(|_| list(&dir).exists());
    h.change(State::send);
    h.frames_until(|_| !list(&dir).parent().unwrap().exists());
    assert_eq!(posted(&h.rt, "POST", MESSAGES).len(), 1);
}

#[test]
fn a_message_that_failed_waits_for_try_again_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = general_in(&dir);
    refuse(&h);
    write(&mut h, "look at this");
    h.change(|state| {
        state.stage_image(vec![1, 2, 3]);
        state.reply_to(MessageId::new(3005));
        state.toggle_reply_ping();
        state.send();
    });
    h.frames_until(|rt| failed(rt).is_some());

    let mut h = h.restart();
    general(&mut h);
    h.frames_until(|rt| failed(rt).is_some());
    for _ in 0..30 {
        h.rt.frame(0.1);
    }
    let message = failed(&h.rt).unwrap();
    assert_eq!(message.raw, "look at this");
    assert_eq!(message.attachments[0].name, "image.png");
    assert!(
        matches!(&message.delivery, Delivery::Failed(error) if error.contains("Missing Permissions"))
    );
    assert_eq!(posted(&h.rt, "POST", MESSAGES).len(), 1);

    let id = message.id;
    h.change(|state| state.retry(id));
    h.frames_until(|rt| posted(rt, "POST", MESSAGES).len() == 2);
    let again = posted(&h.rt, "POST", MESSAGES).remove(1);
    assert_eq!(again["content"], "look at this");
    assert_eq!(again["attachments"][0]["filename"], "image.png");
    assert_eq!(again["message_reference"]["message_id"], "3005");
    assert_eq!(again["allowed_mentions"]["replied_user"], false);
    h.frames_until(|rt| rt.state.client().unwrap().uploading == 0);
    assert!(failed(&h.rt).is_none());
    h.frames_until(|_| !list(&dir).exists());
}

struct Stuck;

impl Middleware for Stuck {
    fn name(&self) -> &'static str {
        "Stuck"
    }

    fn request<'a>(&'a self, endpoint: &'a mut Endpoint) -> Option<Answer<'a>> {
        endpoint.written()?;
        Some(Box::pin(std::future::pending()))
    }
}

#[test]
fn a_message_still_being_sent_comes_back_as_not_sent() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = general_in(&dir);
    write(&mut h, "almost");
    h.change(|state| {
        state.plugins.layers().set([Arc::new(Stuck) as _]);
        state.send();
    });
    let mut h = h.restart();
    general(&mut h);
    h.frames_until(|rt| failed(rt).is_some());
    let message = failed(&h.rt).unwrap();
    assert_eq!(message.raw, "almost");
    assert!(matches!(&message.delivery, Delivery::Failed(error) if error.contains("interrupted")));
    assert!(posted(&h.rt, "POST", MESSAGES).is_empty());
    let id = message.id;
    h.change(|state| state.discard(id));
    h.frames_until(|_| !list(&dir).exists());
}

#[test]
fn a_voice_message_waits_through_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = general_in(&dir);
    h.click("record-voice");
    h.change(|state| {
        state.audio_event(AudioEvent::Recording {
            seconds: 1.5,
            level: 200,
        });
        state.audio_event(AudioEvent::Recorded(Recorded {
            ogg: b"OggS".to_vec(),
            seconds: 1.5,
            waveform: vec![0, 255],
        }));
    });
    let mut h = h.restart();
    general(&mut h);
    h.frames_until(|rt| rt.find("voice-note").is_some());
    assert_eq!(client(&h).voice_note.as_ref().unwrap().levels, [200]);
    assert!(posted(&h.rt, "POST", MESSAGES).is_empty());
    h.click("send-recording");
    h.frames_until(|rt| !posted(rt, "POST", MESSAGES).is_empty());
    let sent = posted(&h.rt, "POST", MESSAGES).remove(0);
    assert_eq!(sent["flags"], 8192);
    assert_eq!(sent["attachments"][0]["duration_secs"], 1.5);
}

#[test]
fn logging_out_removes_what_was_not_sent() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = general_in(&dir);
    write(&mut h, "half a thought");
    h.change(|state| state.stage_image(vec![1, 2, 3]));
    h.frames_until(|_| list(&dir).exists());
    let other = dir.path().join("unsent/1001");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("unsent.json"), "{}").unwrap();
    h.change(|state| {
        let ada = SavedAccount {
            account: Account {
                kind: AccountKind::User,
                token: "MTAwMQ.a.b".to_owned(),
            },
            name: None,
            picture: None,
        };
        state.windows.parked_mut().push(ada.into());
        state.log_out_of(Some(0));
    });
    h.frames_until(|_| !other.exists());
    assert!(list(&dir).exists());
    h.change(State::logout);
    h.frames_until(|_| !list(&dir).parent().unwrap().exists());
}

#[test]
fn a_broken_file_is_ignored_and_replaced() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(list(&dir).parent().unwrap()).unwrap();
    std::fs::write(list(&dir), "{\"boxes\": {\"2101\": ").unwrap();
    let mut h = general_in(&dir);
    assert!(client(&h).composer.text.is_empty());
    write(&mut h, "new");
    let mut h = h.restart();
    general(&mut h);
    assert_eq!(client(&h).composer.text, "new");
}

#[test]
fn switching_accounts_keeps_messages_that_failed() {
    let mut h = in_general();
    refuse(&h);
    write(&mut h, "stay with me");
    h.change(State::send);
    h.frames_until(|rt| failed(rt).is_some());
    h.change(|state| {
        let second = SavedAccount {
            account: Account {
                kind: AccountKind::User,
                token: "second".to_owned(),
            },
            name: None,
            picture: None,
        };
        state.windows.parked_mut().push(second.into());
        state.switch_account(0);
    });
    h.frames_until(connected);
    h.change(|state| state.switch_account(0));
    h.frames_until(|rt| connected(rt) && failed(rt).is_some());
    assert_eq!(failed(&h.rt).unwrap().raw, "stay with me");
    assert_eq!(posted(&h.rt, "POST", MESSAGES).len(), 1);
}
