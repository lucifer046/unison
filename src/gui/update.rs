//! Self-update for the Linux downloads that no package manager looks after: the AppImage
//! and the .tar.gz. Installs from apt or the AUR are updated by the system, so nothing
//! here runs for them, nor on Windows or macOS.
//!
//! A release carries `update.json` (version + SHA-256 of each file) and `update.json.sig`,
//! an Ed25519 signature made with a key that only the release workflow has. The matching
//! public key is compiled in, so a tampered download is refused whatever server sent it.

use anyhow::Result;

/// What an update attempt led to.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    UpToDate,
    /// Replaced on disk; the new version runs from the next start.
    Installed(String),
    /// Newer version found, but the program's folder can't be written to.
    CannotWrite(String),
}

impl Outcome {
    /// Text for the window. Nothing to say when up to date.
    pub fn notice(&self) -> Option<String> {
        match self {
            Outcome::UpToDate => None,
            Outcome::Installed(v) => Some(format!(
                "Updated to version {v}. It starts the next time you open Unison Audio."
            )),
            Outcome::CannotWrite(v) => Some(format!(
                "Version {v} is available, but this copy can't replace itself. Download it from {RELEASES}"
            )),
        }
    }
}

pub const RELEASES: &str = "https://github.com/lucifer046/unison-audio/releases/latest";

#[cfg(not(target_os = "linux"))]
mod imp {
    use super::*;

    pub fn self_updating() -> bool {
        false
    }

    pub fn update() -> Result<Outcome> {
        anyhow::bail!("this version does not update itself: get the newest one from {RELEASES}")
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use anyhow::{Context, bail, ensure};
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::time::Duration;

    /// Ed25519 public key as hex, written by `packaging/make-keys.sh`. Empty = no updates.
    const PUBLIC_KEY: &str = include_str!("../../packaging/keys/update.pub");
    const MAX_DOWNLOAD: u64 = 100 * 1024 * 1024;
    /// Sits next to the program in the .tar.gz, and nowhere else.
    const PORTABLE_MARKER: &str = "portable.txt";

    #[derive(serde::Deserialize)]
    struct Manifest {
        version: String,
        /// File name -> SHA-256 (hex).
        files: HashMap<String, String>,
    }

    struct Install {
        program: PathBuf,
        asset: &'static str,
        archive: bool,
    }

    fn install() -> Option<Install> {
        if let Some(file) = std::env::var_os("APPIMAGE") {
            return Some(Install {
                program: file.into(),
                asset: "unison-audio-x86_64.AppImage",
                archive: false,
            });
        }
        let program = std::env::current_exe().ok()?;
        program.with_file_name(PORTABLE_MARKER).exists().then_some(Install {
            program,
            asset: "unison-audio-linux-x86_64.tar.gz",
            archive: true,
        })
    }

    pub fn self_updating() -> bool {
        install().is_some() && !PUBLIC_KEY.trim().is_empty()
    }

    pub fn update() -> Result<Outcome> {
        let Some(install) = install() else {
            bail!(
                "this copy is updated by your package manager:\n  \
                 Debian, Ubuntu:  sudo apt update && sudo apt upgrade\n  \
                 Arch:            get the newest PKGBUILD from {RELEASES}"
            );
        };
        ensure!(!PUBLIC_KEY.trim().is_empty(), "this build has no update key");
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(300)))
            .user_agent("unison-audio")
            .https_only(true)
            .build()
            .into();
        let get = |name: &str| -> Result<Vec<u8>> {
            let mut answer = agent
                .get(format!("{RELEASES}/download/{name}"))
                .call()
                .with_context(|| format!("download {name}"))?;
            let body = answer.body_mut().with_config().limit(MAX_DOWNLOAD).read_to_vec();
            body.with_context(|| format!("download {name}"))
        };
        let manifest = verified(&get("update.json")?, &get("update.json.sig")?, PUBLIC_KEY)?;
        if !is_newer(&manifest.version, env!("CARGO_PKG_VERSION")) {
            return Ok(Outcome::UpToDate);
        }
        // Look before downloading 12 MB for nothing (e.g. /opt, owned by root).
        let folder = install.program.parent().context("program folder")?;
        let temp = folder.join(format!(".unison-audio-update-{}", std::process::id()));
        if std::fs::File::create(&temp).is_err() {
            return Ok(Outcome::CannotWrite(manifest.version));
        }
        let done = (|| {
            let wanted = manifest.files.get(install.asset);
            let wanted = wanted.with_context(|| format!("the release has no {}", install.asset))?;
            let mut bytes = get(install.asset)?;
            let hash = hex(ring::digest::digest(&ring::digest::SHA256, &bytes).as_ref());
            ensure!(hash.eq_ignore_ascii_case(wanted), "the download is damaged");
            if install.archive {
                bytes = unpack(bytes)?;
            }
            replace(&install.program, &temp, &bytes)
        })();
        if done.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        done.map(|()| Outcome::Installed(manifest.version))
    }

    fn verified(json: &[u8], signature: &[u8], public_key: &str) -> Result<Manifest> {
        let key = unhex(public_key.trim()).context("bad update key")?;
        ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
            .verify(json, signature)
            .map_err(|_| anyhow::anyhow!("the update is not signed by Unison Audio"))?;
        serde_json::from_slice(json).context("read update.json")
    }

    /// The program inside the .tar.gz, unpacked by the system's `tar`.
    fn unpack(archive: Vec<u8>) -> Result<Vec<u8>> {
        let mut tar = Command::new("tar")
            .args(["-xzO", "-f", "-", "unison-audio/unison-audio"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .context("run tar")?;
        let mut input = tar.stdin.take().context("run tar")?;
        let feed = std::thread::spawn(move || input.write_all(&archive));
        let mut program = Vec::new();
        tar.stdout.take().context("run tar")?.read_to_end(&mut program)?;
        let _ = feed.join();
        ensure!(
            tar.wait()?.success() && !program.is_empty(),
            "could not unpack the update"
        );
        Ok(program)
    }

    /// Swap the program in one step: a crash leaves the old or the new one, never half.
    /// The running copy keeps its old file until it exits.
    fn replace(program: &Path, temp: &Path, bytes: &[u8]) -> Result<()> {
        let mode = std::fs::metadata(program).map_or(0o755, |m| m.permissions().mode() | 0o100);
        let mut file = std::fs::File::create(temp)?;
        file.write_all(bytes)?;
        file.set_permissions(std::fs::Permissions::from_mode(mode))?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(temp, program).context("replace the program")
    }

    fn is_newer(new: &str, current: &str) -> bool {
        let parts = |v: &str| -> Option<[u32; 3]> {
            let mut p = v.trim_start_matches('v').split('.').map(|n| n.parse().ok());
            Some([p.next()??, p.next()??, p.next()??])
        };
        matches!((parts(new), parts(current)), (Some(n), Some(c)) if n > c)
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn unhex(s: &str) -> Option<Vec<u8>> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
            .collect()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use ring::signature::{Ed25519KeyPair, KeyPair};

        #[test]
        fn only_newer_versions_count() {
            assert!(is_newer("0.5.1", "0.5.0"));
            assert!(is_newer("v0.10.0", "0.9.9"));
            assert!(!is_newer("0.5.0", "0.5.0"));
            assert!(!is_newer("0.4.9", "0.5.0"));
            assert!(!is_newer("nonsense", "0.5.0"));
        }

        #[test]
        fn only_our_signature_is_accepted() {
            let ours = Ed25519KeyPair::from_seed_unchecked(&[1; 32]).unwrap();
            let other = Ed25519KeyPair::from_seed_unchecked(&[2; 32]).unwrap();
            let key = hex(ours.public_key().as_ref());
            let json = br#"{"version":"9.0.0","files":{"a":"00"}}"#;
            let good = ours.sign(json);
            assert_eq!(verified(json, good.as_ref(), &key).unwrap().version, "9.0.0");
            assert!(verified(json, other.sign(json).as_ref(), &key).is_err());
            let changed = br#"{"version":"9.0.1","files":{"a":"00"}}"#;
            assert!(verified(changed, good.as_ref(), &key).is_err());
        }

        #[test]
        fn the_program_is_unpacked_and_swapped_in() {
            let dir = std::env::temp_dir().join(format!("unison-audio-update-{}", std::process::id()));
            let inner = dir.join("unison-audio");
            std::fs::create_dir_all(&inner).unwrap();
            std::fs::write(inner.join("unison-audio"), b"new program").unwrap();
            let tar = Command::new("tar")
                .args(["-cz", "-C"])
                .arg(&dir)
                .arg("unison-audio")
                .output()
                .unwrap();
            let program = dir.join("installed");
            std::fs::write(&program, b"old").unwrap();
            let bytes = unpack(tar.stdout).unwrap();
            replace(&program, &dir.join("temp"), &bytes).unwrap();
            assert_eq!(std::fs::read(&program).unwrap(), b"new program");
            assert_ne!(std::fs::metadata(&program).unwrap().permissions().mode() & 0o100, 0);
            assert!(!dir.join("temp").exists());
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

/// Is this a copy that has to update itself?
pub fn self_updating() -> bool {
    imp::self_updating()
}

/// Look for a newer release and install it. Takes as long as the download: call it from
/// a worker thread.
pub fn update() -> Result<Outcome> {
    imp::update()
}
