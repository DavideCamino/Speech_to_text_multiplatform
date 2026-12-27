//! Stable release discovery and, for installed Windows builds, verified staging.
use anyhow::{Context, Result, ensure};
use reqwest::{Client, Response};
use semver::Version;
use serde::Deserialize;
use std::time::Duration;

const REPOSITORY: &str = "DavideCamino/Speech_to_text_multiplatform";
const MAX_RELEASE_BYTES: usize = 1024 * 1024;

#[derive(Debug)]
pub(crate) struct Release {
    pub version: Version,
    pub page: String,
    #[cfg(windows)]
    pub installer: Option<windows::Installer>,
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    #[cfg(any(windows, test))]
    #[serde(default)]
    assets: Vec<Asset>,
}

fn newer_release(raw: &GitHubRelease, current: &Version) -> Option<Release> {
    let version = Version::parse(raw.tag_name.strip_prefix('v')?).ok()?;
    if raw.draft
        || raw.prerelease
        || !version.pre.is_empty()
        || !version.cmp_precedence(current).is_gt()
    {
        return None;
    }
    Some(Release {
        page: format!(
            "https://github.com/{REPOSITORY}/releases/tag/{}",
            raw.tag_name
        ),
        version,
        #[cfg(windows)]
        installer: installer_assets(raw).and_then(windows::Installer::for_current_installation),
    })
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?)
}

fn client(timeout: Duration) -> reqwest::ClientBuilder {
    Client::builder()
        .user_agent(concat!("Speech2Text/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .connect_timeout(Duration::from_secs(5))
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
}

async fn bounded_body(mut response: Response, max_bytes: usize) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            chunk.len() <= max_bytes - body.len(),
            "Update metadata is too large"
        );
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

pub(crate) fn check() -> Result<Option<Release>> {
    runtime()?.block_on(async {
        let response = client(Duration::from_secs(10))
            .build()?
            .get(format!(
                "https://api.github.com/repos/{REPOSITORY}/releases/latest"
            ))
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .send()
            .await?
            .error_for_status()?;
        let raw: GitHubRelease =
            serde_json::from_slice(&bounded_body(response, MAX_RELEASE_BYTES).await?)
                .context("Could not read the latest release")?;
        Ok(newer_release(
            &raw,
            &Version::parse(env!("CARGO_PKG_VERSION"))?,
        ))
    })
}

#[cfg(any(windows, test))]
const CHECKSUM_NAME: &str = "Speech2Text-installer.sha256";
#[cfg(any(windows, test))]
const MAX_CHECKSUM_BYTES: usize = 4096;
#[cfg(any(windows, test))]
const MAX_INSTALLER_BYTES: u64 = 512 * 1024 * 1024;

#[cfg(any(windows, test))]
#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
}

#[cfg(any(windows, test))]
#[derive(Clone, Debug)]
struct InstallerAssets {
    tag: String,
    name: String,
    size: u64,
}

#[cfg(any(windows, test))]
impl InstallerAssets {
    fn url(&self, name: &str) -> String {
        format!(
            "https://github.com/{REPOSITORY}/releases/download/{}/{name}",
            self.tag
        )
    }
}

#[cfg(any(windows, test))]
fn installer_assets(release: &GitHubRelease) -> Option<InstallerAssets> {
    let version = Version::parse(release.tag_name.strip_prefix('v')?).ok()?;
    let name = format!("Speech2Text-{version}-windows-x86_64-setup.exe");
    let find_size = |name, max| {
        let mut matches = release.assets.iter().filter(|asset| asset.name == name);
        let asset = matches.next()?;
        (matches.next().is_none() && asset.state == "uploaded" && (1..=max).contains(&asset.size))
            .then_some(asset.size)
    };
    find_size(CHECKSUM_NAME, MAX_CHECKSUM_BYTES as u64)?;
    let size = find_size(name.as_str(), MAX_INSTALLER_BYTES)?;
    Some(InstallerAssets {
        tag: release.tag_name.clone(),
        name,
        size,
    })
}

#[cfg(any(windows, test))]
fn checksum_for(body: &[u8], name: &str) -> Result<String> {
    let manifest = std::str::from_utf8(body)?;
    let mut lines = manifest.lines();
    let entry = lines.next().context("Empty installer checksum")?;
    let (digest, file) = entry
        .split_once(' ')
        .context("Invalid installer checksum")?;
    ensure!(
        digest.len() == 64
            && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
            && (file.strip_prefix(' ').or_else(|| file.strip_prefix('*')) == Some(name))
            && lines.next().is_none(),
        "Invalid installer checksum entry"
    );
    Ok(digest.to_ascii_lowercase())
}

#[cfg(any(windows, test))]
fn verify_installer(bytes: u64, size: u64, actual_digest: &str, digest: &str) -> Result<()> {
    ensure!(bytes == size, "Installer download is incomplete");
    ensure!(actual_digest == digest, "Installer checksum does not match");
    Ok(())
}

#[cfg(windows)]
pub(crate) use windows::Prepared;

#[cfg(windows)]
mod windows {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::{fs, io::Write, os::windows::ffi::OsStringExt, path::PathBuf, process::Command};
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY, RegGetValueW,
    };

    const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{4AC91456-10AD-4FCE-94A7-7726C5881DD5}_is1";
    const HELPER: &str = "speech2text-updater.exe";
    const STAGED_INSTALLER: &str = "speech2text-setup.exe";

    #[derive(Clone, Debug)]
    pub(crate) struct Installer {
        assets: InstallerAssets,
        helper: PathBuf,
    }

    fn install_location() -> Option<PathBuf> {
        let key: Vec<_> = UNINSTALL_KEY.encode_utf16().chain([0]).collect();
        let name: Vec<_> = "InstallLocation".encode_utf16().chain([0]).collect();
        let mut data = vec![0u16; 32_768];
        let mut bytes = (data.len() * size_of::<u16>()) as u32;
        // SAFETY: NUL-terminated inputs and a writable buffer of `bytes` bytes.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
                std::ptr::null_mut(),
                data.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if status != 0 {
            return None;
        }
        let end = data.iter().position(|&value| value == 0)?;
        (end > 0).then(|| PathBuf::from(std::ffi::OsString::from_wide(&data[..end])))
    }

    // Explicit, bounded redirect allowlist for GitHub release assets. No request
    // follows a location returned in the release JSON itself.
    fn asset_client() -> Result<Client> {
        Ok(client(Duration::from_secs(15 * 60))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                let url = attempt.url();
                if attempt.previous().len() >= 5
                    || url.scheme() != "https"
                    || !matches!(
                        url.host_str(),
                        Some(
                            "github.com"
                                | "release-assets.githubusercontent.com"
                                | "objects.githubusercontent.com"
                        )
                    )
                    || url.port().is_some()
                    || !url.username().is_empty()
                    || url.password().is_some()
                {
                    return attempt.error("Unexpected installer download redirect");
                }
                attempt.follow()
            }))
            .build()?)
    }

    impl Installer {
        pub(super) fn for_current_installation(assets: InstallerAssets) -> Option<Self> {
            if !cfg!(target_arch = "x86_64") {
                return None;
            }
            let bin = install_location()?.join("bin");
            let installed_exe = bin.join("speech2text.exe").canonicalize().ok()?;
            let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
            let helper = bin.join(HELPER);
            (exe == installed_exe && helper.is_file()).then_some(Self { assets, helper })
        }

        pub(crate) fn prepare(self) -> Result<Prepared> {
            runtime()?.block_on(self.download())
        }

        async fn download(self) -> Result<Prepared> {
            let client = asset_client()?;
            let checksum = client
                .get(self.assets.url(CHECKSUM_NAME))
                .timeout(Duration::from_secs(20))
                .send()
                .await?
                .error_for_status()?;
            let digest = checksum_for(
                &bounded_body(checksum, MAX_CHECKSUM_BYTES).await?,
                &self.assets.name,
            )?;
            let mut response = client
                .get(self.assets.url(&self.assets.name))
                .send()
                .await?
                .error_for_status()?;
            let directory = tempfile::Builder::new()
                .prefix("speech2text-update-")
                .tempdir()?;
            let path = directory.path().join(STAGED_INSTALLER);
            let mut setup = fs::File::create_new(&path)?;
            let mut hasher = Sha256::new();
            let mut bytes = 0;
            while let Some(chunk) = response.chunk().await? {
                bytes += chunk.len() as u64;
                ensure!(
                    bytes <= self.assets.size,
                    "Installer exceeds the expected size"
                );
                setup.write_all(&chunk)?;
                hasher.update(&chunk);
            }
            verify_installer(
                bytes,
                self.assets.size,
                &format!("{:x}", hasher.finalize()),
                &digest,
            )?;
            setup.flush()?;
            drop(setup);

            // Preserve Internet-zone metadata for Windows' normal download checks.
            let mut zone = path.as_os_str().to_os_string();
            zone.push(":Zone.Identifier");
            fs::write(PathBuf::from(zone), b"[ZoneTransfer]\r\nZoneId=3\r\n")
                .context("Could not mark the installer as downloaded from the Internet")?;
            fs::copy(self.helper, directory.path().join(HELPER))
                .context("Could not stage the update helper")?;
            Ok(Prepared(directory))
        }
    }

    pub(crate) struct Prepared(tempfile::TempDir);

    impl Prepared {
        pub(crate) fn launch_after_exit(self) -> Result<()> {
            let directory = self.0.path();
            // No arguments from the network and no interpreter. The helper
            // waits for this process and finds the setup beside its own image.
            Command::new(directory.join(HELPER))
                .arg(std::process::id().to_string())
                .current_dir(directory)
                .spawn()
                .context("Could not start the Windows update helper")?;
            let _ = self.0.keep();
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> GitHubRelease {
        GitHubRelease {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            assets: vec![],
        }
    }

    #[test]
    fn offers_only_a_newer_stable_semver() {
        let current = Version::parse("2.9.0+build").unwrap();
        let latest = newer_release(&release("v2.10.0"), &current).unwrap();
        assert_eq!(latest.version.to_string(), "2.10.0");
        assert!(latest.page.ends_with("/releases/tag/v2.10.0"));
        for tag in [
            "v2.9.0",
            "v2.9.0+other",
            "v2.8.9",
            "v3.0.0-rc.1",
            "3.0",
            "v3.0.0/../test",
        ] {
            assert!(newer_release(&release(tag), &current).is_none(), "{tag}");
        }
        let mut raw = release("v3.0.0");
        raw.draft = true;
        assert!(newer_release(&raw, &current).is_none());
        raw.draft = false;
        raw.prerelease = true;
        assert!(newer_release(&raw, &current).is_none());
    }

    #[test]
    fn installer_requires_both_exact_uploaded_assets() {
        let mut raw = release("v2.10.0");
        let name = "Speech2Text-2.10.0-windows-x86_64-setup.exe";
        raw.assets.push(Asset {
            name: name.into(),
            state: "uploaded".into(),
            size: 128,
        });
        assert!(installer_assets(&raw).is_none());
        raw.assets.push(Asset {
            name: CHECKSUM_NAME.into(),
            state: "uploaded".into(),
            size: 120,
        });
        let assets = installer_assets(&raw).unwrap();
        assert_eq!(assets.size, 128);
        assert_eq!(assets.name, name);
        assert!(
            assets
                .url(name)
                .ends_with(&format!("/releases/download/v2.10.0/{name}"))
        );
        raw.assets[0].size = MAX_INSTALLER_BYTES + 1;
        assert!(installer_assets(&raw).is_none());
        raw.assets[0].size = 128;
        raw.assets[0].name = "Speech2Text-windows-x86_64.zip".into();
        assert!(installer_assets(&raw).is_none());
    }

    #[test]
    fn rejects_incomplete_and_corrupted_downloads() {
        use sha2::{Digest, Sha256};
        let digest = |body: &[u8]| format!("{:x}", Sha256::digest(body));
        let expected = digest(b"installer");
        assert!(verify_installer(9, 9, &digest(b"installer"), &expected).is_ok());
        assert!(verify_installer(8, 9, &digest(b"installe"), &expected).is_err());
        assert!(verify_installer(9, 9, &digest(b"intstaler"), &expected).is_err());
    }

    #[test]
    fn checksum_requires_a_single_valid_entry_for_this_installer() {
        let digest = "ab".repeat(32);
        let expected = "test-setup.exe";
        let entry = format!("{digest}  {expected}\r\n");
        assert_eq!(checksum_for(entry.as_bytes(), expected).unwrap(), digest);
        assert!(checksum_for(entry.as_bytes(), "other-setup.exe").is_err());
        assert!(checksum_for(entry.repeat(2).as_bytes(), expected).is_err());
        assert!(
            checksum_for(
                format!("{}  {expected}", "zz".repeat(32)).as_bytes(),
                expected
            )
            .is_err()
        );
    }
}
