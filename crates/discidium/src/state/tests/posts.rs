use super::servers::{asked, in_server, says, write};
use super::*;

const PATH: &str = "/channels/2104/threads?use_nested_fields=true";

fn in_forum() -> Harness {
    let mut h = in_server();
    h.click("channel-2104");
    h.frames_until(|rt| rt.find("post-2121").is_some());
    h
}

#[test]
fn a_post_with_a_tag_and_a_file_is_made_and_opened() {
    let mut h = in_forum();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("notes.txt");
    std::fs::write(&file, "hello").unwrap();
    h.click("new-post");
    write(&mut h, "My project");
    h.click("post-body");
    write(&mut h, "Have a look");
    h.click("post-tag-7201");
    h.change(|state| state.stage(vec![file]));
    assert_eq!(h.state().client().unwrap().files.len(), 0);
    h.click("manage-submit");
    h.frames_until(|rt| {
        let client = rt.state.client().unwrap();
        let open = client.snapshot.channel.as_ref();
        open.is_some_and(|open| open.title == "My project") && client.manage.dialog.is_none()
    });
    let body = asked(h.state(), "POST", PATH)[0].body.clone().unwrap();
    assert_eq!(body["applied_tags"], json!(["7201"]));
    assert_eq!(body["message"]["content"], "Have a look");
    assert_eq!(body["message"]["attachments"][0]["filename"], "notes.txt");
    h.click("channel-2104");
    h.frames_until(|rt| rt.find("new-post").is_some());
    h.click("new-post");
    let kept = h.state().client().unwrap().manage.post().unwrap();
    assert!(kept.title.text.is_empty(), "a finished post isn't kept");
}

#[test]
fn an_empty_post_says_what_is_missing() {
    let mut h = in_forum();
    h.click("new-post");
    h.click("manage-submit");
    h.rt.frame(0.0);
    assert!(says(&h, "Give your post a title first."));
    h.click("post-title");
    write(&mut h, "Title");
    h.click("manage-submit");
    h.rt.frame(0.0);
    assert!(says(&h, "Write something or attach a file first."));
    assert!(asked(h.state(), "POST", PATH).is_empty());
}

#[test]
fn closing_a_half_written_post_keeps_it() {
    let mut h = in_forum();
    h.click("new-post");
    write(&mut h, "Half an idea");
    h.click("post-tag-7202");
    h.click("manage-cancel");
    assert!(h.rt.find("post-title").is_none());
    h.click("new-post");
    let post = h.state().client().unwrap().manage.post().unwrap();
    assert_eq!(post.title.text, "Half an idea");
    assert_eq!(post.tags.len(), 1);
}

#[test]
fn an_unfinished_post_comes_back_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let in_forum = |h: &mut Harness| {
        h.frames_until(connected);
        h.click("guild-2000");
        h.click("channel-2104");
        h.frames_until(|rt| {
            rt.find("post-2121").is_some() && rt.state.client().unwrap().keeping.seen.is_some()
        });
        h.click("new-post");
    };
    let mut h = Harness::build_in(Recording::demo(), None, Some(dir.path().to_owned()));
    in_forum(&mut h);
    write(&mut h, "Half an idea");
    h.click("post-body");
    write(&mut h, "It goes like");
    h.click("post-tag-7202");
    h.change(|state| state.stage_image(vec![1, 2, 3]));

    let mut h = h.restart();
    in_forum(&mut h);
    h.frames_until(|rt| rt.find("post-title").is_some());
    let post = h.state().client().unwrap().manage.post().unwrap();
    assert_eq!(post.title.text, "Half an idea");
    assert_eq!(post.body.text, "It goes like");
    assert_eq!((post.tags.len(), post.files.len()), (1, 1));
    h.change(|state| {
        let post = state.client_mut().unwrap().manage.post_mut().unwrap();
        post.title.clear();
        post.body.clear();
        post.files.clear();
    });
    h.frames_until(|_| !dir.path().join("unsent/1000").exists());
}
