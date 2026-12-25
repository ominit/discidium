use rune_update::feed::ManifestCache;
use rune_update::model::{
    BuildChannel, InstallKind, LinuxPkgKind, TargetArch, TargetOs, TargetPlatform,
};
use rune_update::transport::{HttpRequest, HttpResponse, TransportError};
use serde_json::json;

use super::*;

struct Manifest(String);

impl Transport for Manifest {
    fn get(&self, _request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: Box::new(std::io::Cursor::new(self.0.clone().into_bytes())),
        })
    }
}

#[test]
fn a_check_learns_about_every_version_since_this_one() {
    let entry = |version: &str| json!({"version": version, "notes": "- Fix calls\n"});
    let history = ["0.1.0-7", "0.1.0-6", "0.1.0-5"].map(entry);
    let manifest = json!({
        "schema": 1,
        "app": SLUG,
        "artifact": SLUG,
        "channel": "stable",
        "sequence": 3,
        "release": {
            "version": "0.1.0-7",
            "rollout_percent": 100,
            "history": history,
            "targets": {"linux-x64-appimage": {
                "url": "https://example.com/discidium.AppImage",
                "size": 1,
                "sha256": "0".repeat(64),
            }},
        },
    });
    let news = Arc::new(News::default());
    let releases = Releases {
        feed: GitHubReleasesFeed::latest_download(OWNER, SLUG),
        news: Arc::clone(&news),
    };
    let outcome = releases.check(&CheckCtx {
        transport: &Manifest(manifest.to_string()),
        platform: TargetPlatform {
            os: TargetOs::Linux,
            arch: TargetArch::X86_64,
            install: InstallKind::Linux(LinuxPkgKind::AppImage),
        },
        current_version: "0.1.0-5",
        installed_sha256: None,
        build_channel: BuildChannel::Stable,
        feed_channel: "stable",
        rollout_bucket: 0,
        preferred_targets: &["linux-x64-appimage"],
        cache: Some(&ManifestCache::new()),
    });
    assert!(
        matches!(outcome, Ok(FeedOutcome::Available(_))),
        "{outcome:?}"
    );
    let versions: Vec<_> = news
        .up_to("0.1.0-7")
        .into_iter()
        .map(|release| release.version)
        .collect();
    assert_eq!(versions, ["0.1.0-7", "0.1.0-6"]);
}
