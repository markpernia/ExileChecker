//! Download only. A successful transfer leaves a signed, versioned directory for
//! later verification. Nothing here opens the archive or launches a program.
pub mod install;
use super::{INSTALLED, Version};
use aws_lc_rs::{
    digest::{Context, SHA256},
    signature::{ED25519, UnparsedPublicKey},
};
use std::{
    fs::{self, File},
    io::{Read, Write},
    os::windows::fs::MetadataExt,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

const KEY: &[u8; 32] = include_bytes!("../../release-ed25519.pub");
const ROOT: &str = "https://github.com/markpernia/ExileChecker/releases/download";
pub const MAX_BYTES: u64 = 32 * 1024 * 1024;
pub const PROGRESS: u32 = WM_APP + 40;
const NETWORK: &str = "Download interrupted. Try again.";
const DISK: &str = "Cannot save the update. Check space and permissions.";
const INVALID: &str = "Invalid release manifest. Download blocked.";
const CANCELLED: &str = "Download canceled.";
type Result<T> = std::result::Result<T, &'static str>;

pub struct Package {
    version: Version,
    bytes: u64,
    dir: PathBuf,
}

fn allowed_redirect(url: &str) -> bool {
    url.parse::<ureq::http::Uri>().ok().is_some_and(|uri| {
        uri.scheme_str() == Some("https")
            && uri
                .authority()
                .is_some_and(|a| a.as_str() == "release-assets.githubusercontent.com")
            && uri.path().starts_with("/github-production-release-asset/")
    })
}

fn get(agent: &ureq::Agent, url: &str) -> Result<impl Read + use<>> {
    let request = |url: &str| {
        agent
            .get(url)
            .header("Accept-Encoding", "identity")
            .call()
            .map_err(|_| NETWORK)
    };
    let mut response = request(url)?;
    if response.status().as_u16() == 302 {
        let target = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .filter(|v| allowed_redirect(v))
            .ok_or("Unexpected download location. Download blocked.")?;
        response = request(target)?;
    }
    if response.status().as_u16() != 200 {
        return Err(NETWORK);
    }
    Ok(response.into_body().into_reader())
}

fn small(reader: impl Read, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| NETWORK)?;
    if bytes.len() as u64 > limit {
        return Err(INVALID);
    }
    Ok(bytes)
}

// Sign the exact two LF-terminated lines emitted by scripts/package.ps1.
// The ZIP filename binds the signature to this version, product and platform.
fn authenticate<'a>(key: &[u8], data: &'a [u8], sig: &[u8], zip: &str) -> Result<&'a str> {
    UnparsedPublicKey::new(&ED25519, key)
        .verify(data, sig)
        .map_err(|_| "Invalid update signature. Download blocked.")?;
    let text = std::str::from_utf8(data).map_err(|_| INVALID)?;
    let mut lines = text.split_terminator('\n');
    let mut hash = "";
    for file in ["ExileChecker.exe", zip] {
        let (digest, name) = lines
            .next()
            .and_then(|s| s.split_once("  "))
            .ok_or(INVALID)?;
        if name != file
            || digest.len() != 64
            || !digest
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        {
            return Err(INVALID);
        }
        hash = digest;
    }
    if lines.next().is_some() || !text.ends_with('\n') {
        return Err(INVALID);
    }
    Ok(hash)
}

struct Staging(PathBuf);
impl Drop for Staging {
    fn drop(&mut self) {
        // Only the three files created inside this newly allocated directory.
        for file in ["package.zip", "manifest.sha256", "manifest.sig"] {
            let _ = fs::remove_file(self.0.join(file));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

fn running(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(CANCELLED)
    } else {
        Ok(())
    }
}

fn disk_error(error: std::io::Error) -> &'static str {
    use windows_sys::Win32::Foundation::{ERROR_VIRUS_DELETED, ERROR_VIRUS_INFECTED};
    match error.raw_os_error().map(|code| code as u32) {
        Some(ERROR_VIRUS_INFECTED | ERROR_VIRUS_DELETED) => {
            "Security software blocked the update. Check protection history."
        }
        _ => DISK,
    }
}

// A download may be quarantined when the writer closes. Verify the actual
// staged file before reporting it ready, even if the transfer hash matched.
fn verify_saved(path: &std::path::Path, expected: &[u8], cancel: &AtomicBool) -> Result<()> {
    let mut file = File::open(path).map_err(disk_error)?.take(MAX_BYTES + 1);
    let mut digest = Context::new(&SHA256);
    let mut buf = [0; 32768];
    loop {
        running(cancel)?;
        let n = file.read(&mut buf).map_err(disk_error)?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
    }
    if digest.finish().as_ref() != expected {
        return Err("Saved package changed. Download blocked.");
    }
    Ok(())
}

impl Package {
    fn target(&self) -> PathBuf {
        self.dir.join(format!("v{}", self.version))
    }

    pub fn exists(&self) -> bool {
        self.target().exists()
    }

    pub fn new(version: Version, bytes: u64, dir: PathBuf) -> Option<Self> {
        if !version.build.is_empty()
            || version.to_string().len() > 64
            || !version
                .cmp_precedence(&Version::parse(INSTALLED).unwrap())
                .is_gt()
            || !(1..=MAX_BYTES).contains(&bytes)
        {
            return None;
        }
        Some(Self {
            version,
            bytes,
            dir,
        })
    }

    fn transfer<R: Read>(
        &self,
        key: &[u8],
        mut fetch: impl FnMut(&str) -> Result<R>,
        cancel: &AtomicBool,
        mut progress: impl FnMut(u64),
    ) -> Result<()> {
        let stem = format!("ExileChecker-{}", self.version);
        let zip = format!("{stem}-windows-x64.zip");
        let target = self.target();
        let base = format!("{ROOT}/v{}/", self.version);
        running(cancel)?;
        let manifest = small(fetch(&format!("{base}{stem}.sha256"))?, 1024)?;
        running(cancel)?;
        let signature = small(fetch(&format!("{base}{stem}.sha256.sig"))?, 64)?;
        let expected = authenticate(key, &manifest, &signature, &zip)?;
        running(cancel)?;
        fs::create_dir_all(&self.dir).map_err(disk_error)?;
        if self
            .dir
            .symlink_metadata()
            .map_err(disk_error)?
            .file_attributes()
            & 0x400
            != 0
        {
            return Err("Update directory cannot be a link.");
        }
        if target.try_exists().map_err(disk_error)? {
            return Err("A download already exists for this version.");
        }
        let path = self
            .dir
            .join(format!(".v{}-{}.part", self.version, std::process::id()));
        fs::create_dir(&path).map_err(disk_error)?;
        let stage = Staging(path);
        running(cancel)?;
        let mut reader = fetch(&format!("{base}{zip}"))?;
        let mut out = File::create_new(stage.0.join("package.zip")).map_err(disk_error)?;
        let mut digest = Context::new(&SHA256);
        let mut buf = [0u8; 32768];
        let mut total = 0;
        let mut percent = 0;
        let mut prefix = Vec::with_capacity(4);
        loop {
            running(cancel)?;
            let n = reader.read(&mut buf).map_err(|_| NETWORK)?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > self.bytes {
                return Err("Unexpected package size. Download blocked.");
            }
            if prefix.len() < 4 {
                prefix.extend_from_slice(&buf[..n.min(4 - prefix.len())]);
            }
            out.write_all(&buf[..n]).map_err(disk_error)?;
            digest.update(&buf[..n]);
            if total * 100 / self.bytes != percent {
                percent = total * 100 / self.bytes;
                progress(percent);
            }
        }
        if total != self.bytes {
            return Err("Incomplete download. Try again.");
        }
        if prefix != b"PK\x03\x04" {
            return Err("Expected a Windows ZIP package.");
        }
        let transferred = digest.finish();
        let actual = transferred
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        if actual != expected {
            return Err("Package checksum mismatch. Download blocked.");
        }
        out.sync_all().map_err(disk_error)?;
        drop(out);
        verify_saved(&stage.0.join("package.zip"), transferred.as_ref(), cancel)?;
        for (file, data) in [("manifest.sha256", manifest), ("manifest.sig", signature)] {
            let mut f = File::create_new(stage.0.join(file)).map_err(disk_error)?;
            f.write_all(&data)
                .and_then(|_| f.sync_all())
                .map_err(disk_error)?;
        }
        running(cancel)?;
        fs::rename(&stage.0, target).map_err(disk_error)?;
        Ok(())
    }

    pub fn start(self, hwnd: isize) -> std::io::Result<Job> {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        std::thread::Builder::new()
            .name("update-download".into())
            .spawn(move || {
                let send = |event| {
                    if tx.send(event).is_ok() {
                        // A wakeup only. Never pass pointers or strings through the window queue.
                        unsafe {
                            PostMessageW(hwnd as _, PROGRESS, 0, 0);
                        }
                    }
                };
                let agent = ureq::Agent::config_builder()
                    .https_only(true)
                    .max_redirects(0)
                    .proxy(None)
                    .http_status_as_error(false)
                    .user_agent(concat!("ExileChecker/", env!("CARGO_PKG_VERSION")))
                    .max_response_header_size(32768)
                    .timeout_connect(Some(Duration::from_secs(8)))
                    .timeout_per_read(Some(Duration::from_secs(10)))
                    .timeout_global(Some(Duration::from_secs(90)))
                    .build()
                    .new_agent();
                let result = self.transfer(
                    KEY,
                    |url| get(&agent, url),
                    &flag,
                    |n| send(Event::Progress(n)),
                );
                send(Event::Done(result));
            })?;
        Ok(Job { cancel, rx })
    }
}

pub enum Event {
    Progress(u64),
    Done(Result<()>),
}
pub struct Job {
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Event>,
}
impl Job {
    pub fn next(&self) -> Option<Event> {
        match self.rx.try_recv() {
            Ok(event) => Some(event),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Event::Done(Err(NETWORK))),
        }
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::{
        digest::digest,
        signature::{Ed25519KeyPair, KeyPair},
    };
    use std::io::Cursor;

    fn package(label: &str, len: u64) -> Package {
        let dir = std::env::temp_dir().join(format!(
            "ec-download-{}-{label}-{}",
            std::process::id(),
            super::super::now()
        ));
        fs::create_dir(&dir).unwrap();
        Package::new(Version::new(9999, 0, 1), len, dir).unwrap()
    }

    #[test]
    fn blocked_or_changed_download_is_not_ready() {
        for code in [225, 226] {
            assert!(disk_error(std::io::Error::from_raw_os_error(code)).contains("blocked"));
        }
        assert_eq!(disk_error(std::io::Error::from_raw_os_error(5)), DISK);
        let pkg = package("changed", 4);
        let path = pkg.dir.join("package.zip");
        let cancel = AtomicBool::new(false);
        let hash = digest(&SHA256, b"good");
        assert!(verify_saved(&path, hash.as_ref(), &cancel).is_err());
        fs::write(&path, b"oops").unwrap();
        assert!(verify_saved(&path, hash.as_ref(), &cancel).is_err());
        fs::write(&path, b"good").unwrap();
        verify_saved(&path, hash.as_ref(), &cancel).unwrap();
        fs::remove_dir_all(pkg.dir).unwrap();
    }

    fn fixture(zip: &[u8]) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let key = Ed25519KeyPair::generate().unwrap();
        let hash = digest(&SHA256, zip)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let text = format!(
            "{}  ExileChecker.exe\n{hash}  ExileChecker-9999.0.1-windows-x64.zip\n",
            "0".repeat(64)
        );
        let sig = key.sign(text.as_bytes());
        (
            key.public_key().as_ref().to_vec(),
            text.into_bytes(),
            sig.as_ref().to_vec(),
        )
    }

    #[test]
    fn only_exact_https_asset_redirects() {
        let ok = "https://release-assets.githubusercontent.com/github-production-release-asset/1/abc?x=3";
        assert!(allowed_redirect(ok));
        for other in [
            ok.replace("https:", "http:"),
            ok.replace(".com/", ".com.example.org/"),
            ok.replace(".com/", ".com@other.net/"),
            ok.replace(".com/", ".com:8080/"),
            ok.replace("github-production-release-asset", "other"),
        ] {
            assert!(!allowed_redirect(&other))
        }
    }

    #[test]
    fn refuses_downgrades_and_bad_sizes() {
        let mk = |v: &str, n| Package::new(Version::parse(v).unwrap(), n, PathBuf::new());
        assert!(mk(INSTALLED, 100).is_none());
        assert!(mk("0.0.1", 100).is_none());
        assert!(mk("9999.0.0", 0).is_none());
        assert!(mk("9999.0.0", MAX_BYTES + 1).is_none());
        assert!(small(&[0u8; 65][..], 64).is_err());
    }

    #[test]
    fn rejects_wrong_key_version_and_modified_manifest() {
        let (key, mut data, sig) = fixture(b"zip");
        let name = "ExileChecker-9999.0.1-windows-x64.zip";
        assert!(authenticate(&key, &data, &sig, name).is_ok());
        assert!(authenticate(KEY, &data, &sig, name).is_err());
        assert!(authenticate(&key, &data, &sig, "ExileChecker-9999.0.2-windows-x64.zip").is_err());
        data[0] = b'1';
        assert!(authenticate(&key, &data, &sig, name).is_err());
    }

    #[test]
    fn signed_package_streams_progress_and_only_stages_files() {
        let mut zip = vec![42u8; 110_000];
        zip[..4].copy_from_slice(b"PK\x03\x04");
        let (key, data, sig) = fixture(&zip);
        let p = package("ok", zip.len() as u64);
        let mut progress = Vec::new();
        let mut responses = [data.clone(), sig.clone(), zip.clone()].into_iter();
        p.transfer(
            &key,
            |url| {
                assert!(url.starts_with(&format!("{ROOT}/v9999.0.1/ExileChecker-9999.0.1")));
                Ok(Cursor::new(responses.next().unwrap()))
            },
            &AtomicBool::new(false),
            |n| progress.push(n),
        )
        .unwrap();
        assert_eq!(progress.last(), Some(&100));
        assert!(progress.len() > 1 && progress.windows(2).all(|pair| pair[0] < pair[1]));
        let target = p.target();
        assert_eq!(fs::read_dir(&target).unwrap().count(), 3);
        assert_eq!(fs::read(target.join("package.zip")).unwrap(), zip);
        assert_eq!(fs::read(target.join("manifest.sha256")).unwrap(), data);
        assert_eq!(fs::read(target.join("manifest.sig")).unwrap(), sig);
        drop(Staging(target));
        fs::remove_dir(&p.dir).unwrap();
    }

    #[test]
    fn failed_or_canceled_download_never_becomes_ready() {
        for case in 0..6 {
            let mut zip = vec![42u8; 70000];
            zip[..4].copy_from_slice(b"PK\x03\x04");
            let (key, data, mut sig) = fixture(&zip);
            let p = package(&format!("bad{case}"), zip.len() as u64);
            match case {
                0 => sig[0] ^= 1,
                1 => zip[45] ^= 1,
                2 => zip.truncate(100),
                3 => zip.push(1),
                _ => {}
            }
            let cancel = AtomicBool::new(false);
            let mut responses = [data, sig, zip].into_iter();
            let result = p.transfer(
                &key,
                |url| {
                    if url.ends_with(".zip") && case == 5 {
                        return Err(NETWORK);
                    }
                    Ok(Cursor::new(responses.next().unwrap()))
                },
                &cancel,
                |_| {
                    if case == 4 {
                        cancel.store(true, Ordering::Release)
                    }
                },
            );
            assert!(result.is_err());
            if case == 0 {
                assert_eq!(responses.len(), 1);
            }
            if case == 4 {
                assert_eq!(result, Err(CANCELLED));
            }
            assert_eq!(fs::read_dir(&p.dir).unwrap().count(), 0);
            fs::remove_dir(&p.dir).unwrap();
        }
    }

    #[test]
    #[ignore = "reads the signed 1.2.0 release into memory without installing"]
    fn github_checksum_redirect() {
        let version = "1.2.0";
        let stem = format!("ExileChecker-{version}");
        let base = format!("{ROOT}/v{version}/{stem}");
        let agent = crate::market::agent();
        let sums = small(get(&agent, &format!("{base}.sha256")).unwrap(), 1024).unwrap();
        let signature = small(get(&agent, &format!("{base}.sha256.sig")).unwrap(), 64).unwrap();
        let zip = format!("{stem}-windows-x64.zip");
        let expected = authenticate(KEY, &sums, &signature, &zip).unwrap();
        let archive = small(
            get(&agent, &format!("{base}-windows-x64.zip")).unwrap(),
            MAX_BYTES,
        )
        .unwrap();
        let hash = digest(&SHA256, &archive)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        assert!(archive.starts_with(b"PK\x03\x04"));
        assert_eq!(hash, expected);
        assert!(authenticate(KEY, &sums, &[], &zip).is_err());
    }
}
