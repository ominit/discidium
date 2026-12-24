use std::io::Cursor;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use rune_update::engine::UpdateEngine;
use rune_update::feed::{FeedOutcome, GitHubReleasesFeed};
use rune_update::model::{InstallKind, LinuxPkgKind, TargetArch, TargetOs, TargetPlatform};
use rune_update::store::MemoryUpdateStore;
use rune_update::transport::{HttpResponse, TransportError};
use sigstore_verify::types::Sha256Hash;

use super::*;

const GITHUB_CLI: &str = include_str!("tests/github-cli.json");
const GITHUB_CLI_DOWNLOAD: &str =
    "12bccbf21c9e85fc4a291a1cc701b875534f460433197ef4aa7924cfbe2d7554";
const GITHUB_CLI_RELEASES: &str = "212613049@refs/heads/trunk";
const SAVED: &str = "2026-12-24T00:00:00Z";

#[derive(Default)]
struct Saved {
    reachable: &'static [&'static str],
    asked: AtomicUsize,
}

impl Transport for Saved {
    fn get(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        let path = self
            .reachable
            .iter()
            .find_map(|site| request.url.strip_prefix(site))
            .ok_or_else(|| TransportError::Network("unreachable".to_owned()))?;
        let body: Option<&'static [u8]> = match path {
            "/timestamp.json" => Some(include_bytes!("tests/timestamp")),
            "/166.snapshot.json" => Some(include_bytes!("tests/snapshot")),
            "/14.targets.json" => Some(include_bytes!("tests/targets")),
            path if path.starts_with("/targets/") => Some(include_bytes!("tests/trusted_root")),
            _ => None,
        };
        Ok(HttpResponse {
            status: if body.is_some() { 200 } else { 404 },
            headers: Vec::new(),
            body: Box::new(Cursor::new(body.unwrap_or_default())),
        })
    }
}

fn knowing(instance: SigstoreInstance, sigstore: &Arc<Saved>) -> GitHubBuild {
    GitHubBuild {
        trusted: Mutex::new(Arc::new(instance.embedded_trusted_root().unwrap())),
        transport: Arc::clone(sigstore) as Arc<dyn Transport>,
        now: || SAVED.parse().unwrap(),
    }
}

fn who_built(build: &GitHubBuild, download: &str) -> Result<String, String> {
    let download = Sha256Hash::from_hex(download).unwrap();
    let bundle = Bundle::from_json(GITHUB_CLI).unwrap();
    build
        .builder(&Artifact::from(download), &bundle)
        .map_err(|error| error.to_string())
}

#[test]
fn tells_which_repository_and_branch_built_a_download() {
    let sigstore = Arc::new(Saved::default());
    let build = knowing(SigstoreInstance::PublicGood, &sigstore);
    let builder = who_built(&build, GITHUB_CLI_DOWNLOAD);
    assert_eq!(builder.as_deref(), Ok(GITHUB_CLI_RELEASES));
    assert_eq!(sigstore.asked.load(Ordering::Relaxed), 0);
}

#[test]
fn only_accepts_builds_from_its_own_repository_and_branch() {
    let build = knowing(SigstoreInstance::PublicGood, &Arc::new(Saved::default()));
    let download = Artifact::from(Sha256Hash::from_hex(GITHUB_CLI_DOWNLOAD).unwrap());
    let check = |allowed: &str| {
        build
            .check(&[VerificationKey::new(allowed)], &download, GITHUB_CLI)
            .map_err(|error| error.to_string())
    };
    assert_eq!(check(GITHUB_CLI_RELEASES), Ok(()));
    for allowed in [RELEASES, "212613049@refs/heads/other", "1@refs/heads/trunk"] {
        let error = check(allowed).unwrap_err();
        assert!(error.contains(GITHUB_CLI_RELEASES), "{error}");
    }
}

#[test]
fn refuses_a_download_that_was_changed() {
    let sigstore = Arc::new(Saved {
        reachable: &[SIGSTORE],
        ..Saved::default()
    });
    let build = knowing(SigstoreInstance::PublicGood, &sigstore);
    let changed = GITHUB_CLI_DOWNLOAD.replace("12bc", "12bd");
    let error = who_built(&build, &changed).unwrap_err();
    assert!(error.contains("signature was refused"), "{error}");
}

#[test]
fn gets_new_keys_from_sigstore_when_the_ones_it_has_are_too_old() {
    for site in [&[SIGSTORE], &[SIGSTORE_FOR_WINDOWS_10]] {
        let sigstore = Arc::new(Saved {
            reachable: site,
            ..Saved::default()
        });
        let build = knowing(SigstoreInstance::Staging, &sigstore);
        let builder = who_built(&build, GITHUB_CLI_DOWNLOAD);
        assert_eq!(builder.as_deref(), Ok(GITHUB_CLI_RELEASES));
        let asked = sigstore.asked.load(Ordering::Relaxed);
        assert!(asked > 0);
        who_built(&build, GITHUB_CLI_DOWNLOAD).unwrap();
        assert_eq!(sigstore.asked.load(Ordering::Relaxed), asked);
    }
}

#[test]
fn refuses_what_it_cannot_check_while_sigstore_is_unreachable() {
    let build = knowing(SigstoreInstance::Staging, &Arc::new(Saved::default()));
    assert!(who_built(&build, GITHUB_CLI_DOWNLOAD).is_err());
}

struct Release(String);

impl Transport for Release {
    fn get(&self, _request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: Box::new(Cursor::new(self.0.clone().into_bytes())),
        })
    }
}

const WINDOWS: TargetPlatform = TargetPlatform {
    os: TargetOs::Windows,
    arch: TargetArch::X86_64,
    install: InstallKind::WindowsBundle,
};
const LINUX: TargetPlatform = TargetPlatform {
    os: TargetOs::Linux,
    arch: TargetArch::X86_64,
    install: InstallKind::Linux(LinuxPkgKind::AppImage),
};
const fn mac(arch: TargetArch) -> TargetPlatform {
    TargetPlatform {
        os: TargetOs::Macos,
        arch,
        install: InstallKind::MacosApp,
    }
}

fn check_for_updates(
    platform: TargetPlatform,
    release: String,
    build: GitHubBuild,
    allowed: SigningKeySet,
) -> Result<FeedOutcome, UpdateError> {
    UpdateEngine::new(
        crate::updates::config(Path::new("unused")),
        Arc::new(GitHubReleasesFeed::latest_download("owner", "app")),
        Arc::new(Release(release)),
        Arc::new(MemoryUpdateStore::default()),
    )
    .with_signature_verifier(Arc::new(build))
    .with_signing_keys(allowed)
    .check_feed(
        platform,
        if platform == LINUX {
            &["linux-x64-appimage"]
        } else {
            &[]
        },
    )
}

fn release(signature: Option<&str>) -> String {
    let mut target = serde_json::json!({
        "url": "https://example.com/discidium.zip",
        "size": 1,
        "sha256": GITHUB_CLI_DOWNLOAD,
    });
    if let Some(signature) = signature {
        target["signature"] = signature.into();
    }
    serde_json::json!({
        "schema": 1,
        "app": "discidium",
        "artifact": "discidium",
        "channel": "stable",
        "sequence": 1,
        "release": {
            "version": "99.0.0",
            "rollout_percent": 100,
            "targets": { "windows-x86_64": target },
        },
    })
    .to_string()
}

#[test]
fn refuses_updates_without_a_signature_or_with_one_for_something_else() {
    for signature in [None, Some("nonsense"), Some(GITHUB_CLI)] {
        let sigstore = Arc::new(Saved {
            reachable: &[SIGSTORE],
            ..Saved::default()
        });
        let outcome = check_for_updates(
            WINDOWS,
            release(signature),
            knowing(SigstoreInstance::PublicGood, &sigstore),
            SigningKeySet::from_keys([VerificationKey::new(GITHUB_CLI_RELEASES)]),
        );
        let error = outcome.unwrap_err().to_string();
        assert!(error.contains("signature"), "{error}");
    }
}

#[test]
#[ignore = "the release job runs this on the update it is about to publish"]
fn installed_copies_accept_the_new_release() {
    let path = std::env::var_os("DISCIDIUM_RELEASE").expect("DISCIDIUM_RELEASE is not set");
    let release = std::fs::read_to_string(path).unwrap();
    for platform in [
        WINDOWS,
        LINUX,
        mac(TargetArch::Aarch64),
        mac(TargetArch::X86_64),
    ] {
        let build = GitHubBuild::new(Arc::new(Saved::default())).unwrap();
        let outcome = check_for_updates(platform, release.clone(), build, releases()).unwrap();
        assert!(
            matches!(outcome, FeedOutcome::Available(_)),
            "{platform:?}: {outcome:?}"
        );
    }
}
