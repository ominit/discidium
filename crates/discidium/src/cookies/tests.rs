use std::time::Duration;

use discidium_core::net::client::cookie::CookieStore;
use discidium_core::net::client::header::HeaderValue;

use super::*;

#[test]
fn cookies_are_saved_privately_and_loaded_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested").join("cookies.json");
    let url = "https://discord.com/".parse().unwrap();
    let cookies = open(Some(path.clone()));
    let value = HeaderValue::from_static("device=a; Max-Age=1000; Path=/; Secure");
    cookies.set_cookies(&mut std::iter::once(&value), &url);
    for _ in 0..500 {
        if path.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let again = open(Some(path));
    let sent = again.cookies(&url, discidium_core::net::client::Version::HTTP_11);
    assert!(format!("{sent:?}").contains("device=a"), "{sent:?}");
}
