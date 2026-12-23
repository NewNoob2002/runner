//! Shared trust boundary for the Linux and Windows GT packages.
use std::io::Read;
use std::path::Path;
use std::time::Duration;

use anyhow::{ensure, Context as _, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use minisign_verify::{PublicKey, Signature};
use reqwest::blocking::Client;
use serde::Deserialize;

pub(super) const PUBLIC_KEY: &str = include_str!("../../../../packaging/gt-update-public-key");
// Never accept the upstream key, even if copied into the GT key file with a new comment or ID.
const UPSTREAM: &str = include_str!("../../../../packaging/windows-update-public-key");

pub(super) fn trusted_key(key: &str) -> Result<PublicKey> {
    let decoded = PublicKey::decode(key)?;
    let raw = |text: &str| STANDARD.decode(text.lines().nth(1).unwrap_or_default());
    let bytes = raw(key)?;
    ensure!(
        bytes.len() == 42
            && bytes.starts_with(b"Ed")
            && Some(&bytes[10..]) != raw(UPSTREAM)?.get(10..),
        "Expected a dedicated Runner GT update key"
    );
    Ok(decoded)
}

fn verify(bytes: &[u8], name: &str, signature: &str, key: &str) -> Result<()> {
    let signature = STANDARD.decode(signature.trim())?;
    let signature = Signature::decode(std::str::from_utf8(&signature)?)?;
    trusted_key(key)?
        .verify(bytes, &signature, false)
        .context("verify GT update signature")?;
    // A mirror could otherwise relabel an older, correctly signed installer with a newer stamp.
    ensure!(
        signature
            .trusted_comment()
            .rsplit('\t')
            .next()
            .and_then(|field| field.strip_prefix("file:"))
            == Some(name),
        "Signed update name does not match"
    );
    Ok(())
}

pub(super) fn verify_file(path: &Path, name: &str, signature: &str, key: &str) -> Result<()> {
    verify(&std::fs::read(path)?, name, signature, key)
}

#[derive(Deserialize)]
pub(super) struct Release {
    pub assets: Vec<Asset>,
}

#[derive(Deserialize)]
pub(super) struct Asset {
    pub name: String,
    pub state: String,
    pub browser_download_url: String,
    pub size: u64,
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    #[serde(flatten)]
    release: Release,
}

fn parse_manifest(
    bytes: &[u8],
    signature: &str,
    key: &str,
    installed: &str,
) -> Result<Option<Release>> {
    verify(bytes, "runner-gt.json", signature, key)?;
    let Manifest { version, release } = serde_json::from_slice(bytes)?;
    let parsed = semver::Version::parse(&version)?;
    ensure!(
        parsed.pre.is_empty() && parsed.build.is_empty(),
        "Invalid GT version"
    );
    for asset in &release.assets {
        let name = &asset.name;
        ensure!(
            (name.starts_with(&format!("Runner-GT_{version}_linux-"))
                || name.starts_with(&format!("Runner-GT-Setup-{version}.")))
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
                && asset.browser_download_url == format!("https://github.com/NewNoob2002/runner/releases/download/gt-v{version}/{name}"),
            "Invalid GT release asset"
        );
    }
    Ok((parsed > semver::Version::parse(installed)?).then_some(release))
}

pub(super) fn http_client() -> Result<Client> {
    Client::builder()
        .user_agent(concat!("Runner-GT/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(10 * 60))
        .build()
        .context("create update client")
}

pub(super) fn fetch_release(client: &Client, url: &str) -> Result<Option<Release>> {
    let get = |url: &str| -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        client
            .get(url)
            .timeout(Duration::from_secs(20))
            .send()?
            .error_for_status()?
            .take(65537)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 65536, "GT update metadata too large");
        Ok(bytes)
    };
    let bytes = get(url)?;
    let signature = get(&format!("{url}.sig"))?;
    parse_manifest(
        &bytes,
        std::str::from_utf8(&signature)?,
        PUBLIC_KEY,
        env!("CARGO_PKG_VERSION"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    const TEST_KEY: &str = include_str!("../../tests/fixtures/updates/public-key");
    const PACKAGE: &[u8] = include_bytes!("../../tests/fixtures/updates/installer.txt");
    const SIGNATURE: &str = include_str!("../../tests/fixtures/updates/installer.txt.sig");

    #[test]
    fn only_a_configured_gt_key_enables_updates() {
        for key in ["", "not a key", UPSTREAM] {
            assert!(trusted_key(key).is_err());
        }
        assert!(trusted_key(TEST_KEY).is_ok());
        assert_eq!(
            super::super::updates_enabled(),
            trusted_key(PUBLIC_KEY).is_ok()
        );
    }

    #[test]
    fn signature_authenticates_contents_and_filename() {
        verify(PACKAGE, "installer.txt", SIGNATURE, TEST_KEY).unwrap();
        assert!(verify(b"tampered", "installer.txt", SIGNATURE, TEST_KEY).is_err());
        assert!(verify(PACKAGE, "newer.exe", SIGNATURE, TEST_KEY).is_err());
        assert!(verify(PACKAGE, "installer.txt", "invalid", TEST_KEY).is_err());
        assert!(verify(PACKAGE, "installer.txt", SIGNATURE, UPSTREAM).is_err());
    }

    #[test]
    #[ignore = "run via script/test-gt-release.py --test-binary"]
    fn signed_release_round_trip() {
        let root = std::path::PathBuf::from(std::env::var_os("RUNNER_GT_TEST_RELEASE").unwrap());
        let key = std::fs::read_to_string(root.join("packaging/gt-update-public-key")).unwrap();
        let dir = root.join("packages");
        let mut bytes = std::fs::read(dir.join("runner-gt.json")).unwrap();
        let sig = std::fs::read_to_string(dir.join("runner-gt.json.sig")).unwrap();
        let release = parse_manifest(&bytes, &sig, &key, "98.0.0")
            .unwrap()
            .unwrap();
        for installed in ["99.0.0", "100.0.0"] {
            assert!(parse_manifest(&bytes, &sig, &key, installed)
                .unwrap()
                .is_none());
        }
        assert_eq!(release.assets.len(), 10);
        bytes.push(b' ');
        assert!(parse_manifest(&bytes, &sig, &key, "98.0.0").is_err());
        for asset in release
            .assets
            .iter()
            .filter(|asset| !asset.name.ends_with(".sig"))
        {
            let path = dir.join(&asset.name);
            let sig = std::fs::read_to_string(dir.join(format!("{}.sig", asset.name))).unwrap();
            verify_file(&path, &asset.name, &sig, &key).unwrap();
            assert!(verify_file(&path, "renamed", &sig, &key).is_err());
            assert!(verify_file(&path, &asset.name, &sig, TEST_KEY).is_err());
        }
    }

    #[test]
    #[ignore = "set RUNNER_GT_UPSTREAM_PACKAGE to an upstream package with its adjacent .sig"]
    fn rejects_a_genuine_upstream_package() {
        let path =
            std::path::PathBuf::from(std::env::var_os("RUNNER_GT_UPSTREAM_PACKAGE").unwrap());
        let name = path.file_name().unwrap().to_str().unwrap();
        let sig = std::fs::read_to_string(path.with_file_name(format!("{name}.sig"))).unwrap();
        let signature = STANDARD.decode(sig.trim()).unwrap();
        let signature = Signature::decode(std::str::from_utf8(&signature).unwrap()).unwrap();
        PublicKey::decode(UPSTREAM)
            .unwrap()
            .verify(&std::fs::read(&path).unwrap(), &signature, false)
            .unwrap();
        assert!(verify_file(&path, name, &sig, TEST_KEY).is_err());
        assert!(verify_file(&path, name, &sig, PUBLIC_KEY).is_err());
    }
}
