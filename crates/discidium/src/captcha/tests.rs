use std::sync::mpsc;

use discidium_core::net::Transport;

use super::*;

fn captcha() -> Captcha {
    Captcha {
        service: Some("hcaptcha".to_owned()),
        site_key: Some("site".to_owned()),
        request_data: Some("</script><b>".to_owned()),
        ..Captcha::default()
    }
}

#[tokio::test]
async fn the_answer_comes_back_from_the_page() {
    let (shown, url) = mpsc::channel();
    let solving = tokio::spawn(solve(captcha(), move |url| shown.send(url).unwrap()));
    let url = tokio::task::spawn_blocking(move || url.recv().unwrap())
        .await
        .unwrap();
    let transport = Transport::bot().unwrap();
    let page = transport.page(&url).send().await.unwrap();
    assert_eq!(page.headers()["content-type"], "text/html; charset=utf-8");
    let page = page.text().await.unwrap();
    assert!(page.contains(r#""siteKey":"site""#), "{page}");
    assert!(!page.contains("</script><b>"));
    let (root, _) = url.rsplit_once('/').unwrap();
    let guess = transport.page(&format!("{root}/guess")).send().await;
    assert_eq!(guess.unwrap().status().as_u16(), 404);

    let sent = transport
        .api(discidium_core::net::client::Method::POST, &url)
        .body("the-answer")
        .send()
        .await
        .unwrap();
    assert!(sent.status().is_success());
    assert_eq!(solving.await.unwrap().unwrap(), "the-answer");
}

#[tokio::test]
async fn other_captcha_services_are_refused() {
    let other = Captcha {
        service: Some("recaptcha_enterprise".to_owned()),
        ..captcha()
    };
    let result = solve(other, |_| panic!("nothing to show")).await;
    assert!(matches!(result, Err(LoginError::CaptchaUnavailable(_))));
}
