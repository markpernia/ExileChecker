use super::*;
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use std::os::windows::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let path = env::temp_dir().join(format!(
            "ec-update-{}-{}",
            process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn archive(extra: &str) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for name in REQUIRED
        .into_iter()
        .chain(["icons/Orb.png", extra])
        .filter(|s| !s.is_empty())
    {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"new").unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn rechecks_saved_signature_and_zip() {
    let dir = Temp::new();
    let data = archive("");
    let key = Ed25519KeyPair::generate().unwrap();
    let public = key.public_key().as_ref();
    let package = Package::new(
        "9999.0.0".parse().unwrap(),
        data.len() as u64,
        dir.0.clone(),
    )
    .unwrap();
    let manifest = format!(
        "{}  ExileChecker.exe\n{}  ExileChecker-9999.0.0-windows-x64.zip\n",
        sha(b"new"),
        sha(&data)
    );
    let target = package.target();
    fs::create_dir(&target).unwrap();
    fs::write(target.join("manifest.sha256"), &manifest).unwrap();
    fs::write(
        target.join("manifest.sig"),
        key.sign(manifest.as_bytes()).as_ref(),
    )
    .unwrap();
    fs::write(target.join("package.zip"), &data).unwrap();
    let (bytes, expected) = package.verified(public).unwrap();
    extract(bytes, &expected, &dir.0.join("new")).unwrap();
    assert!(package.verified(KEY).is_err());
    fs::write(target.join("package.zip"), vec![0; data.len()]).unwrap();
    assert!(package.verified(public).is_err());
}

#[test]
fn rejects_unsafe_or_unexpected_members_and_wrong_image() {
    for name in [
        "../bad.exe",
        "icons/../evil.png",
        "icons\\a.png",
        "icons/COM1.png",
        "icons/foo:bar.png",
        "icons/orb.png",
        "settings.json",
        "other.dll",
    ] {
        let dir = Temp::new();
        assert!(
            extract(archive(name), &sha(b"new"), &dir.0.join("new")).is_err(),
            "{name}"
        );
    }
    let dir = Temp::new();
    assert!(extract(archive(""), &sha(b"wrong"), &dir.0.join("new")).is_err());
}

fn portable_test() -> Temp {
    let dir = Temp::new();
    fs::create_dir(dir.0.join("icons")).unwrap();
    fs::create_dir(dir.0.join(WORK)).unwrap();
    for file in REQUIRED
        .into_iter()
        .chain(["personal.txt", "icons/Custom.png"])
    {
        fs::write(dir.0.join(file), "old").unwrap();
    }
    portable(&dir.0).unwrap();
    dir
}

#[test]
fn commits_only_package_files_and_blocks_source_checkout() {
    let dir = portable_test();
    let root = &dir.0;
    let work = root.join(WORK);
    let names = extract(archive(""), &sha(b"new"), &work.join("new")).unwrap();
    assert!(replace(root, &work, &names, || Ok(())).is_ok());
    for name in names {
        assert_eq!(fs::read(root.join(name)).unwrap(), b"new");
    }
    for name in ["personal.txt", "icons/Custom.png"] {
        assert_eq!(fs::read(root.join(name)).unwrap(), b"old");
    }
    fs::create_dir(root.join(".git")).unwrap();
    assert!(portable(root).is_err());
}

#[test]
fn locked_exe_or_failed_start_restores_all_files() {
    for locked in [true, false] {
        let dir = portable_test();
        let root = &dir.0;
        let work = root.join(WORK);
        let names = extract(archive(""), &sha(b"new"), &work.join("new")).unwrap();
        let _lock = locked.then(|| {
            File::options()
                .read(true)
                .share_mode(1)
                .open(root.join(EXE))
                .unwrap()
        });
        let mut called = false;
        let result = replace(root, &work, &names, || {
            called = true;
            assert_eq!(fs::read(root.join(EXE))?, b"new");
            Err(io::Error::other("startup failed"))
        });
        assert!(matches!(result, Err(Failure::Unchanged(_))));
        assert_ne!(called, locked);
        for name in REQUIRED {
            assert_eq!(fs::read(root.join(name)).unwrap(), b"old");
        }
        assert!(!root.join("icons/Orb.png").exists());
    }
}

#[test]
fn keep_backup_if_restore_blocked() {
    let dir = portable_test();
    let root = &dir.0;
    let work = root.join(WORK);
    let names = extract(archive(""), &sha(b"new"), &work.join("new")).unwrap();
    let mut lock = None;
    let result = replace(root, &work, &names, || {
        lock = Some(
            File::options()
                .read(true)
                .share_mode(1)
                .open(root.join(EXE))?,
        );
        Err(io::Error::other("cannot restart"))
    });
    assert!(matches!(result, Err(Failure::RecoveryRequired)));
    assert_eq!(fs::read(work.join("backup").join(EXE)).unwrap(), b"old");
}

#[test]
fn child_must_signal_before_exit() {
    if let Some(path) = env::var_os("EXILECHECKER_TEST_READY") {
        if path == "signal" {
            File::create_new("ready").unwrap();
            thread::sleep(Duration::from_millis(600));
        }
        return;
    }
    for signal in [false, true] {
        let dir = Temp::new();
        let child = Command::new(env::current_exe().unwrap())
            .current_dir(&dir.0)
            .arg("child_must_signal_before_exit")
            .env(
                "EXILECHECKER_TEST_READY",
                if signal { "signal" } else { "exit" },
            )
            .stdout(process::Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        assert_eq!(wait_ready(child, &dir.0.join("ready")).is_ok(), signal);
        wait_for_exit(pid).unwrap();
    }
}

#[test]
#[ignore = "requires local packaged release and Node.js"]
fn packaged_archive() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../release");
    let stem = format!("ExileChecker-{INSTALLED}");
    let manifest = fs::read_to_string(base.join(format!("{stem}.sha256"))).unwrap();
    let data = fs::read(base.join(format!("{stem}-windows-x64.zip"))).unwrap();
    let dir = Temp::new();
    let stage = dir.0.join("new");
    let names = extract(data, &manifest[..64], &stage).unwrap();
    assert_eq!(names.len(), 188 + REQUIRED.len());

    // Exercise the real workflow signer against a copy, never the release directory.
    let zip = format!("{stem}-windows-x64.zip");
    fs::copy(base.join(&zip), stage.join(&zip)).unwrap();
    fs::write(stage.join(format!("{stem}.sha256")), &manifest).unwrap();
    let output = Command::new("node")
        .current_dir(base.parent().unwrap())
        .args([
            "--input-type=module",
            "-e",
            r#"
          import { generateKeyPairSync } from 'node:crypto'
          import { release } from './scripts/release-sign.mjs'
          const {publicKey, privateKey} = generateKeyPairSync('ed25519')
          const raw = Buffer.from(publicKey.export({format:'jwk'}).x, 'base64url')
          const secret = privateKey.export({type:'pkcs8', format:'der'}).toString('base64')
          release('sign', process.argv[1], process.argv[2], raw, secret)
          process.stdout.write(raw)
        "#,
            INSTALLED,
        ])
        .arg(&stage)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let sig = fs::read(stage.join(format!("{stem}.sha256.sig"))).unwrap();
    assert_eq!(sig.len(), 64);
    authenticate(&output.stdout, manifest.as_bytes(), &sig, &zip).unwrap();
    assert!(authenticate(KEY, manifest.as_bytes(), &sig, &zip).is_err());
}
