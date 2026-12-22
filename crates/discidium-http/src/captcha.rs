use serde::Deserialize;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Captcha {
    #[serde(default, rename = "captcha_service")]
    pub service: Option<String>,
    #[serde(default, rename = "captcha_sitekey")]
    pub site_key: Option<String>,
    #[serde(default, rename = "captcha_session_id")]
    pub session_id: Option<String>,
    #[serde(default, rename = "captcha_rqdata")]
    pub request_data: Option<String>,
    #[serde(default, rename = "captcha_rqtoken")]
    pub request_token: Option<String>,
    #[serde(default, rename = "should_serve_invisible")]
    pub invisible: bool,
}

impl Captcha {
    pub fn answered(&self, key: String) -> Vec<(&'static str, String)> {
        let mut headers = vec![("x-captcha-key", key)];
        if let Some(token) = &self.request_token {
            headers.push(("x-captcha-rqtoken", token.clone()));
        }
        if let Some(session) = &self.session_id {
            headers.push(("x-captcha-session-id", session.clone()));
        }
        headers
    }
}
