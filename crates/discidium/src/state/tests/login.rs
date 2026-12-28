use qrcodegen::{QrCode, QrCodeEcc};

use super::*;

#[test]
fn the_login_card_stays_put_while_the_phone_login_changes() {
    let mut h = Harness::with_web_app("/web-app");
    h.frames_until(connected);
    h.change(|state| state.logout());
    h.frames_until(|rt| rt.find("new-code").is_some());
    let stages = || {
        let code = "https://example.org/scan/phone-login-code";
        let refused = "error sending request for url (https://discord.com/api/v9/experiments)";
        [
            CodeStage::Loading,
            CodeStage::Ready(QrCode::encode_text(code, QrCodeEcc::Low).unwrap()),
            CodeStage::Scanned {
                username: "ada".to_owned(),
            },
            CodeStage::Stopped("This code expired.".to_owned()),
            CodeStage::Stopped(format!("Couldn't log in with a code: {refused}.").repeat(3)),
        ]
    };
    for (method, field) in [(SignIn::Password, "password"), (SignIn::Token, "token")] {
        h.change(|state| state.use_sign_in(method));
        let mut places = Vec::new();
        for stage in stages() {
            h.change(|state| {
                let form = state.login_form_mut().unwrap();
                form.code.as_mut().unwrap().stage = stage;
            });
            h.rt.frame(0.5);
            places.push([field, "login", "login-code"].map(|key| area(&h, key).unwrap()));
        }
        assert!(
            places.iter().all(|place| *place == places[0]),
            "{method:?}: {places:?}"
        );
        let [_, _, tile] = places[0];
        let button = area(&h, "new-code").unwrap();
        let reason = area(&h, "login-code-stopped").unwrap();
        assert!(reason[1] >= tile[1], "{reason:?} leaves {tile:?}");
        assert!(
            button[1] + button[3] <= tile[1] + tile[3],
            "{button:?} leaves {tile:?}"
        );
    }
}
