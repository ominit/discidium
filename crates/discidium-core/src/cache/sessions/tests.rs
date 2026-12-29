use serde_json::json;

use super::*;
use crate::cache::tests::{event, user};

#[test]
fn separate_desktop_and_web_statuses_do_not_change_the_saved_choice() {
    let mut cache = Cache::default();
    let id = UserId::new(1);
    cache.apply(&event(
        "READY",
        &json!({
            "session_id": "here", "user":user("1", "me"),
            "user_settings": {"status": "online"},
            "sessions": [
                {"session_id":"all", "status":"online","client_info":{"client":"unknown"}},
                {"session_id":"desktop", "status":"online","client_info":{"client":"desktop"}},
                {"session_id":"here", "status":"dnd","client_info":{"client":"web"}},
                {"session_id":"phone", "status":"offline","client_info":{"client":"mobile"}}
            ]
        }),
    ));
    let me = cache.presence(id).unwrap();
    assert_eq!(me.status, Status::Online);
    assert_eq!(me.client_status.desktop, Some(Status::Online));
    assert_eq!(me.client_status.web, Some(Status::Dnd));
    assert_eq!(me.client_status.mobile, None);
    let saved = cache.offline_revision();
    cache.apply(&event(
        "SESSIONS_REPLACE",
        &json!([
            {"session_id":"here","status":"dnd","client_info":{"client":"web"}},
            {"session_id":"other","status":"idle","client_info":{"client":"web"}}
        ]),
    ));
    let me = cache.presence(id).unwrap();
    assert_eq!(me.status, Status::Unknown);
    assert_eq!(cache.combined_status(), None);
    assert_eq!(me.client_status.web, Some(Status::Dnd));
    assert_eq!(me.client_status.desktop, None);
    assert_eq!(cache.saved_status(), Some(Status::Online));
    assert_eq!(cache.offline_revision(), saved);
}
