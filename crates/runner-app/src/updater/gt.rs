//! Shared trust boundary for the Linux and Windows GT packages.
use std::io::Read;
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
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

// Called only by `parse_manifest` after signature verification, and by unit tests.
fn parse_manifest_contents(bytes: &[u8], installed: &str) -> Result<Option<Release>> {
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

fn parse_manifest(
    bytes: &[u8],
    signature: &str,
    key: &str,
    installed: &str,
) -> Result<Option<Release>> {
    verify(bytes, "runner-gt.json", signature, key)?;
    parse_manifest_contents(bytes, installed)
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct UpdateMirror(String);

impl UpdateMirror {
    pub fn parse(input: &str) -> Option<Self> {
        let input = input.trim();
        let rest = input.strip_prefix("https://")?;
        if input.len() > 2048
            || rest.starts_with('/')
            || rest.contains(['@', '\\', '#', '?'])
            || rest.chars().any(|c| c.is_whitespace() || c.is_control())
            || rest.split('/').any(|part| matches!(part, "." | ".."))
        {
            return None;
        }
        let url = url::Url::parse(input).ok()?;
        if !url.has_host()
            || url.port() == Some(0)
            || !url
                .path()
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~'))
        {
            return None;
        }
        Some(Self(format!("{}/", url.as_str().trim_end_matches('/'))))
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn loopback(url: &str) -> Self {
        assert!(url.starts_with("http://127.0.0.1:"));
        Self(format!("{url}/"))
    }

    pub fn prefix(&self) -> &str {
        &self.0
    }
}

pub(super) struct Transport {
    client: Client,
    mirror: Option<UpdateMirror>,
    cancelled: Option<Arc<AtomicBool>>,
}

pub(super) fn http_client(
    mirror: Option<UpdateMirror>,
    cancelled: Option<Arc<AtomicBool>>,
) -> Result<Transport> {
    let client = Client::builder()
        .user_agent(concat!("Runner-GT/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(10 * 60))
        // Only the local test servers use plain HTTP.
        .https_only(!cfg!(test))
        .build()
        .context("create update client")?;
    Ok(Transport {
        client,
        mirror,
        cancelled,
    })
}

#[derive(Debug)]
pub(super) struct ResponseRead;

impl std::fmt::Display for ResponseRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("read update response")
    }
}

fn direct_then_mirror<T>(
    url: &str,
    mirror: Option<&UpdateMirror>,
    mut request: impl FnMut(&str) -> Result<T>,
) -> Result<T> {
    match (request(url), mirror) {
        (Err(error), Some(mirror))
            if error.is::<reqwest::Error>() || error.is::<ResponseRead>() =>
        {
            request(&format!("{}{url}", mirror.prefix()))
        }
        (result, _) => result,
    }
}

impl Transport {
    pub(super) fn get<T>(
        &self,
        url: &str,
        timeout: Duration,
        mut read: impl FnMut(reqwest::blocking::Response) -> Result<T>,
    ) -> Result<T> {
        direct_then_mirror(url, self.mirror.as_ref(), |target| {
            if target != url {
                ensure!(
                    !self
                        .cancelled
                        .as_ref()
                        .is_some_and(|cancelled| cancelled.load(Ordering::Relaxed)),
                    "Download cancelled"
                );
            }
            let response = self
                .client
                .get(target)
                .timeout(timeout)
                .send()?
                .error_for_status()?;
            read(response)
        })
    }

    fn metadata(&self, url: &str) -> Result<Vec<u8>> {
        self.get(url, Duration::from_secs(20), |response| {
            let mut bytes = Vec::new();
            response
                .take(65537)
                .read_to_end(&mut bytes)
                .context(ResponseRead)?;
            ensure!(bytes.len() <= 65536, "GT update metadata too large");
            Ok(bytes)
        })
    }

    pub(super) fn signature(&self, url: &str) -> Result<String> {
        Ok(String::from_utf8(self.metadata(url)?)?)
    }
}

pub(super) fn fetch_release(client: &Transport, url: &str, key: &str) -> Result<Option<Release>> {
    let bytes = client.metadata(url)?;
    let signature = client.signature(&format!("{url}.sig"))?;
    parse_manifest(&bytes, &signature, key, env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod tests {
    use super::*;
    const TEST_KEY: &str = include_str!("../../tests/fixtures/updates/public-key");
    const PACKAGE: &[u8] = include_bytes!("../../tests/fixtures/updates/installer.txt");
    const SIGNATURE: &str = include_str!("../../tests/fixtures/updates/installer.txt.sig");
    const GT_TEST_KEY: &str = include_str!("../../tests/fixtures/updates/gt-test-public-key");
    const GT_TEST_MANIFEST: &[u8] =
        include_bytes!("../../tests/fixtures/updates/gt-test-manifest.json");
    const GT_TEST_MANIFEST_SIG: &str =
        include_str!("../../tests/fixtures/updates/gt-test-manifest.json.sig");

    #[test]
    fn mirror_prefix_is_an_https_base_without_credentials_or_query() {
        for input in [
            "",
            "gh-proxy.org",
            "http://gh-proxy.org",
            "ftp://example.org",
            "https://",
            "https:///example.org",
            "https://user:password@example.org",
            "https://@example.org",
            "https://example.org?q=",
            "https://example.org/#x",
            "https://example.org/a b",
            "https://ex\nample.org",
            "https://example.org:0",
            "https://example.org/a/../b",
            "https://example.org/\\other",
            "https://example.org/%0d%0a",
        ] {
            assert!(UpdateMirror::parse(input).is_none(), "{input:?}");
        }
        for (input, expected) in [
            (" https://GH-proxy.org ", "https://gh-proxy.org/"),
            (
                "https://example.org:8443/gh///",
                "https://example.org:8443/gh/",
            ),
        ] {
            assert_eq!(UpdateMirror::parse(input).unwrap().prefix(), expected);
        }
    }

    #[test]
    fn each_transfer_tries_direct_first_and_retries_only_transport_errors_once() {
        let mirror = UpdateMirror::parse("https://mirror.example/gh").unwrap();
        for file in [
            "runner-gt.json",
            "runner-gt.json.sig",
            "package.deb",
            "installer.exe.sig",
        ] {
            let url =
                format!("https://github.com/NewNoob2002/runner/releases/latest/download/{file}");
            let mut calls = Vec::new();
            let result = direct_then_mirror(&url, Some(&mirror), |target| {
                calls.push(target.to_owned());
                Err::<(), _>(anyhow::anyhow!("interrupted").context(ResponseRead))
            });
            assert!(result.is_err());
            assert_eq!(
                calls,
                [url.clone(), format!("https://mirror.example/gh/{url}")]
            );
            assert_eq!(
                direct_then_mirror(&url, Some(&mirror), |target| Ok(target.to_owned())).unwrap(),
                url
            );
            for (configured, error) in [
                (None, anyhow::anyhow!("network").context(ResponseRead)),
                (Some(&mirror), anyhow::anyhow!("disk full")),
            ] {
                let mut error = Some(error);
                let result: Result<()> = direct_then_mirror(&url, configured, |target| {
                    assert_eq!(target, url);
                    Err(error.take().unwrap())
                });
                assert!(result.is_err());
            }
        }
    }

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
    fn valid_gt_key_rejects_a_signature_from_another_key() {
        assert!(trusted_key(TEST_KEY).is_ok());
        assert!(trusted_key(GT_TEST_KEY).is_ok());
        verify(
            GT_TEST_MANIFEST,
            "runner-gt.json",
            GT_TEST_MANIFEST_SIG,
            GT_TEST_KEY,
        )
        .unwrap();
        assert!(verify(
            GT_TEST_MANIFEST,
            "runner-gt.json",
            GT_TEST_MANIFEST_SIG,
            TEST_KEY,
        )
        .is_err());
    }

    #[test]
    fn manifest_contents_checks_version_names_and_urls() {
        let manifest = |version: &str, name: &str, url: &str| {
            serde_json::to_vec(&serde_json::json!({
                "version": version,
                "assets": [{
                    "name": name,
                    "state": "uploaded",
                    "browser_download_url": url,
                    "size": 123,
                }],
            }))
            .unwrap()
        };
        let valid_url =
            "https://github.com/NewNoob2002/runner/releases/download/gt-v99.0.0/Runner-GT_99.0.0_linux-x64.tar.gz";
        for bad in [
            manifest(
                "99.0.0",
                "Runner-GT_99.0.0_linux-x64.tar.gz",
                "https://github.com/yicheng47/runner/releases/download/gt-v99.0.0/Runner-GT_99.0.0_linux-x64.tar.gz",
            ),
            manifest(
                "99.0.0",
                "Runner_99.0.0_linux-x64.tar.gz",
                "https://github.com/NewNoob2002/runner/releases/download/gt-v99.0.0/Runner_99.0.0_linux-x64.tar.gz",
            ),
            manifest(
                "99.0.0",
                "Runner-Setup-99.0.0.20261223.0900-x64.exe",
                "https://github.com/NewNoob2002/runner/releases/download/gt-v99.0.0/Runner-Setup-99.0.0.20261223.0900-x64.exe",
            ),
            manifest(
                "99.0.0-rc.1",
                "Runner-GT_99.0.0-rc.1_linux-x64.tar.gz",
                "https://github.com/NewNoob2002/runner/releases/download/gt-v99.0.0-rc.1/Runner-GT_99.0.0-rc.1_linux-x64.tar.gz",
            ),
            manifest(
                "99.0.0+build.1",
                "Runner-GT_99.0.0+build.1_linux-x64.tar.gz",
                "https://github.com/NewNoob2002/runner/releases/download/gt-v99.0.0+build.1/Runner-GT_99.0.0+build.1_linux-x64.tar.gz",
            ),
        ] {
            assert!(parse_manifest_contents(&bad, "98.0.0").is_err());
        }
        let valid = manifest("99.0.0", "Runner-GT_99.0.0_linux-x64.tar.gz", valid_url);
        assert!(parse_manifest_contents(&valid, "99.0.0").unwrap().is_none());
        assert!(parse_manifest_contents(&valid, "100.0.0")
            .unwrap()
            .is_none());
        let release = parse_manifest_contents(&valid, "98.0.0").unwrap().unwrap();
        assert_eq!(release.assets.len(), 1);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn fetch_release_retries_once_through_mirror_and_rejects_tampered_manifest_or_signature() {
        use std::io::Write as _;
        use std::net::TcpListener;

        fn serve(
            responses: Vec<(&'static str, Vec<u8>)>,
        ) -> (String, std::thread::JoinHandle<Vec<String>>) {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let handle = std::thread::spawn(move || {
                let mut paths = Vec::new();
                for (status, body) in responses {
                    let (mut stream, _) = listener.accept().unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(5)))
                        .unwrap();
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 1024];
                    loop {
                        let read = stream.read(&mut chunk).unwrap();
                        if read == 0 {
                            break;
                        }
                        buf.extend_from_slice(&chunk[..read]);
                        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    let req = String::from_utf8_lossy(&buf);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or_default()
                        .to_owned();
                    paths.push(path);
                    let header = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    stream.write_all(header.as_bytes()).unwrap();
                    stream.write_all(&body).unwrap();
                    stream.flush().unwrap();
                }
                paths
            });
            (base, handle)
        }

        let mut tampered = GT_TEST_MANIFEST.to_vec();
        tampered.push(b' ');
        for (manifest_body, sig_body, expect_ok) in [
            (
                GT_TEST_MANIFEST.to_vec(),
                GT_TEST_MANIFEST_SIG.as_bytes().to_vec(),
                true,
            ),
            (tampered, GT_TEST_MANIFEST_SIG.as_bytes().to_vec(), false),
            (
                GT_TEST_MANIFEST.to_vec(),
                SIGNATURE.as_bytes().to_vec(),
                false,
            ),
        ] {
            let (direct, direct_server) = serve(vec![
                ("500 Internal Server Error", b"down".to_vec()),
                ("500 Internal Server Error", b"down".to_vec()),
            ]);
            let (mirror, mirror_server) =
                serve(vec![("200 OK", manifest_body), ("200 OK", sig_body)]);
            let url = format!("{direct}/runner-gt.json");
            let client = http_client(Some(UpdateMirror::loopback(&mirror)), None).unwrap();
            let result = fetch_release(&client, &url, GT_TEST_KEY);
            let direct_paths = direct_server.join().unwrap();
            let mirror_paths = mirror_server.join().unwrap();
            assert_eq!(direct_paths, ["/runner-gt.json", "/runner-gt.json.sig"]);
            assert_eq!(mirror_paths, [format!("/{url}"), format!("/{url}.sig")]);
            if expect_ok {
                assert_eq!(result.unwrap().unwrap().assets.len(), 1);
            } else {
                assert!(result.is_err());
            }
        }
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
