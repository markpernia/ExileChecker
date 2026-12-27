//! The helper is a copy of the running client, never code from the download.
use super::{INSTALLED, KEY, Package, SHA256, authenticate, small};
use aws_lc_rs::digest::digest;
use std::{
    collections::HashSet,
    env,
    fs::{self, File},
    io::{self, Cursor, Read, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{self, Command},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::*, System::Threading::*};

const EXE: &str = "ExileChecker.exe";
const HELPER: &str = "apply.exe";
const APPLY: &str = "--apply-update";
const START: &str = "--update-start";
const REQUIRED: [&str; 8] = [
    EXE,
    "README.md",
    "REVIEW.md",
    "REFERENCE-LICENSE.txt",
    "EE2-LICENSE.txt",
    "DEPENDENCIES.txt",
    "RELEASE_NOTES.md",
    "icons/item-names.txt",
];
const RECOVER: &str = "Update recovery incomplete. Keep the .ExileChecker-update folder and its backup for manual recovery.";
const WORK: &str = ".ExileChecker-update";

fn ensure(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other(
            "Update validation failed. Check the package and portable folder.",
        ))
    }
}

fn plain(path: &Path, dir: bool) -> io::Result<()> {
    let m = path.symlink_metadata()?;
    ensure(m.file_attributes() & 0x400 == 0 && if dir { m.is_dir() } else { m.is_file() })
}

fn portable(root: &Path) -> io::Result<()> {
    plain(root, true)?;
    plain(&root.join("icons"), true)?;
    if root.join(".git").try_exists()? || root.join("Cargo.toml").try_exists()? {
        return Err(io::Error::other(
            "Install updates from an extracted portable release outside the source checkout.",
        ));
    }
    for name in REQUIRED {
        plain(&root.join(name), false)?;
    }
    Ok(())
}

fn sha(data: &[u8]) -> String {
    digest(&SHA256, data)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn allowed(name: &str) -> bool {
    REQUIRED.contains(&name)
        || name
            .strip_prefix("icons/")
            .and_then(|s| s.strip_suffix(".png"))
            .is_some_and(|s| {
                !s.is_empty()
                    && s.len() <= 150
                    && s.trim() == s
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b" '-".contains(&b))
                    && !matches!(
                        s.to_ascii_uppercase().as_str(),
                        "CON"
                            | "PRN"
                            | "NUL"
                            | "AUX"
                            | "COM1"
                            | "COM2"
                            | "COM3"
                            | "COM4"
                            | "COM5"
                            | "COM6"
                            | "COM7"
                            | "COM8"
                            | "COM9"
                            | "LPT1"
                            | "LPT2"
                            | "LPT3"
                            | "LPT4"
                            | "LPT5"
                            | "LPT6"
                            | "LPT7"
                            | "LPT8"
                            | "LPT9"
                    )
            })
}

impl Package {
    // Authenticate the same bounded bytes that the archive reader will consume.
    fn verified(&self, key: &[u8]) -> io::Result<(Vec<u8>, String)> {
        plain(&self.dir, true)?;
        let dir = self.target();
        plain(&dir, true)?;
        let read = |name: &str, max| {
            let path = dir.join(name);
            plain(&path, false)?;
            small(File::open(path)?, max).map_err(io::Error::other)
        };
        let manifest = read("manifest.sha256", 1024)?;
        let sig = read("manifest.sig", 64)?;
        let name = format!("ExileChecker-{}-windows-x64.zip", self.version);
        let hash = authenticate(key, &manifest, &sig, &name).map_err(io::Error::other)?;
        let bytes = read("package.zip", self.bytes)?;
        ensure(bytes.len() as u64 == self.bytes && sha(&bytes) == hash)?;
        Ok((bytes, String::from_utf8_lossy(&manifest[..64]).into_owned()))
    }

    pub fn install(&self) -> io::Result<()> {
        let exe = env::current_exe()?;
        let root = exe.parent().unwrap();
        ensure(exe == root.join(EXE))?;
        portable(root)?;
        self.verified(KEY)?;
        let work = root.join(WORK);
        fs::create_dir(&work).map_err(|_| {
            io::Error::other(
                "Cannot create update folder. Check write access or an earlier recovery folder.",
            )
        })?;
        let helper = work.join(HELPER);
        let start = || {
            let mut out = File::create_new(&helper)?;
            io::copy(&mut File::open(&exe)?, &mut out)?;
            out.sync_all()?;
            drop(out);
            Command::new(&helper)
                .current_dir(root)
                .arg(APPLY)
                .arg(process::id().to_string())
                .arg(self.version.to_string())
                .arg(self.bytes.to_string())
                .spawn()?;
            Ok(())
        };
        start().inspect_err(|_| {
            let _ = fs::remove_file(helper);
            let _ = fs::remove_dir(work);
        })
    }
}

fn extract(bytes: Vec<u8>, expected: &str, stage: &Path) -> io::Result<Vec<String>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))?;
    ensure(zip.len() <= 512)?;
    fs::create_dir(stage)?;
    fs::create_dir(stage.join("icons"))?;
    let mut seen = HashSet::new();
    let mut names = Vec::new();
    let mut remaining = 64u64 * 1024 * 1024;
    for i in 0..zip.len() {
        let entry = zip.by_index(i)?;
        let name = entry.name()?.into_owned();
        ensure(
            entry.is_file()
                && !entry.is_symlink()
                && allowed(&name)
                && seen.insert(name.to_ascii_lowercase()),
        )?;
        let size = entry.size();
        let limit = if name == EXE {
            15 * 1024 * 1024
        } else {
            1024 * 1024
        };
        ensure(size > 0 && size <= limit && size <= remaining)?;
        remaining -= size;
        let mut data = Vec::new();
        entry.take(size + 1).read_to_end(&mut data)?;
        ensure(data.len() as u64 == size && (name != EXE || sha(&data) == expected))?;
        let mut f = File::create_new(stage.join(&name))?;
        f.write_all(&data)?;
        f.sync_all()?;
        names.push(name);
    }
    ensure(
        REQUIRED
            .iter()
            .all(|n| seen.contains(&n.to_ascii_lowercase()))
            && names.iter().any(|n| n.ends_with(".png")),
    )?;
    names.sort_by_key(|n| n == EXE);
    Ok(names)
}

enum Failure {
    Unchanged(io::Error),
    RecoveryRequired,
}

impl From<io::Error> for Failure {
    fn from(e: io::Error) -> Self {
        Self::Unchanged(e)
    }
}

// Back up all destinations before the first change. Replace the executable last.
fn replace(
    root: &Path,
    work: &Path,
    names: &[String],
    launch: impl FnOnce() -> io::Result<()>,
) -> Result<(), Failure> {
    let backup = work.join("backup");
    fs::create_dir(&backup)?;
    fs::create_dir(backup.join("icons"))?;
    let mut originals = Vec::new();
    for name in names {
        let path = root.join(name);
        let exists = match path.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => false,
            _ => {
                plain(&path, false)?;
                fs::copy(&path, backup.join(name))?;
                true
            }
        };
        originals.push(exists);
    }
    let mut changed = 0;
    let commit = || {
        for name in names {
            fs::rename(work.join("new").join(name), root.join(name))?;
            changed += 1;
        }
        launch()
    };
    if let Err(e) = commit() {
        let mut failed = false;
        for (name, existed) in names.iter().zip(originals).take(changed).rev() {
            let dest = root.join(name);
            let restored = if existed {
                fs::rename(backup.join(name), dest)
            } else {
                fs::remove_file(dest)
            };
            failed |= restored.is_err();
        }
        return Err(if failed {
            Failure::RecoveryRequired
        } else {
            e.into()
        });
    }
    Ok(())
}

fn launch(root: &Path, version: &str) -> io::Result<()> {
    let ready = root.join(WORK).join("ready");
    ensure(!ready.try_exists()?)?;
    let child = Command::new(root.join(EXE))
        .current_dir(root)
        .arg(START)
        .arg(version)
        .arg(process::id().to_string())
        .spawn()?;
    wait_ready(child, &ready)
}

fn wait_ready(mut child: process::Child, ready: &Path) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
        if ready.is_file() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    if child.kill().is_ok() {
        let _ = child.wait();
    }
    Err(io::Error::other("The new version did not start."))
}

pub fn restarting() -> bool {
    env::args_os().nth(1).as_deref() == Some(START.as_ref())
}

// Called only after the single-instance lock, tray, preferences and app are ready.
pub fn ready() -> io::Result<()> {
    let updated = restarting();
    if !updated && env::args_os().nth(1).as_deref() != Some("--update-restored".as_ref()) {
        return Ok(());
    }
    let mut args = env::args_os().skip(2);
    if updated {
        ensure(args.next().as_deref() == Some(INSTALLED.as_ref()))?;
    }
    let pid = args
        .next()
        .and_then(|a| a.to_str()?.parse::<u32>().ok())
        .ok_or_else(|| io::Error::other("Missing helper process"))?;
    let work = env::current_exe()?.parent().unwrap().join(WORK);
    plain(&work, true)?;
    plain(&work.join(HELPER), false)?;
    if updated {
        File::create_new(work.join("ready"))?;
    }
    // Keep the marker until the helper has seen it. Never delete backups here.
    let _ = thread::Builder::new().spawn(move || {
        if wait_for_exit(pid).is_ok() && plain(&work, true).is_ok() {
            let _ = fs::remove_file(work.join(HELPER));
            if updated {
                let _ = fs::remove_file(work.join("ready"));
            }
            let _ = fs::remove_dir(work);
        }
    });
    if !updated {
        // The helper must be free to exit even if the player is away.
        crate::tray::error(&io::Error::other(
            "The update failed. ExileChecker restarted the previous version. Check free space and folder permissions before trying again.",
        ));
    }
    Ok(())
}

fn wait_for_exit(pid: u32) -> io::Result<()> {
    ensure(pid != 0 && pid != process::id())?;
    // SAFETY: synchronization access only. Close the owned handle after waiting.
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return ensure(GetLastError() == ERROR_INVALID_PARAMETER);
        }
        let result = WaitForSingleObject(handle, 30000);
        CloseHandle(handle);
        ensure(result == WAIT_OBJECT_0)
    }
}

pub fn helper() -> io::Result<bool> {
    let mut args = env::args_os().skip(1);
    if args.next().as_deref() != Some(APPLY.as_ref()) {
        return Ok(false);
    }
    let exe = env::current_exe()?;
    let work = exe.parent().unwrap();
    let root = work
        .parent()
        .ok_or_else(|| io::Error::other("Missing portable folder"))?;
    ensure(exe == root.join(WORK).join(HELPER))?;
    plain(work, true)?;
    portable(root)?;
    let mut next = || {
        args.next()
            .and_then(|a| a.into_string().ok())
            .ok_or_else(|| io::Error::other("Missing update argument"))
    };
    let pid = next()?.parse().map_err(io::Error::other)?;
    let version = next()?.parse().map_err(io::Error::other)?;
    let size = next()?.parse().map_err(io::Error::other)?;
    let dir =
        PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default()).join("ExileChecker/updates");
    ensure(dir.is_absolute())?;
    let package = Package::new(version, size, dir)
        .ok_or_else(|| io::Error::other("Invalid update version"))?;
    wait_for_exit(pid)?;
    let current = root.join(EXE);
    ensure(fs::read(&exe)? == fs::read(&current)?)?;
    let transaction = work.join("transaction");
    let apply = || -> Result<(), Failure> {
        let (bytes, expected) = package.verified(KEY)?;
        let names = extract(bytes, &expected, &transaction.join("new"))?;
        replace(root, &transaction, &names, || {
            plain(&current, false)?;
            ensure(sha(&fs::read(&current)?) == expected)?;
            launch(root, &package.version.to_string())
        })
    };
    let result = match fs::create_dir(&transaction) {
        Ok(()) => {
            let result = apply();
            if matches!(result, Err(Failure::RecoveryRequired)) {
                return Err(io::Error::other(RECOVER));
            }
            let _ = fs::remove_dir_all(&transaction);
            result
        }
        Err(e) => Err(e.into()),
    };
    if let Err(Failure::Unchanged(e)) = result {
        Command::new(current)
            .current_dir(root)
            .arg("--update-restored")
            .arg(process::id().to_string())
            .spawn().map_err(|restart|io::Error::other(format!(
                "The update failed ({e}). Please restart the previous version manually ({restart})."
            )))?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests;
