//! GitHub release checks. Asset URLs are built locally only after a user request.
pub mod download;
use crate::settings::bounded_read;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const READY: u32 = WM_APP + 23;
pub const TIMER: usize = 82;
const DAY: u64 = 86400;
const API: &str = "https://api.github.com/repos/markpernia/ExileChecker/releases";
pub const INSTALLED: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Channel {
    Stable,
    Preview,
}

#[derive(Deserialize)]
struct Release {
    body: Option<String>,
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct Latest {
    stable: Option<Version>,
    preview: Option<Version>,
    #[serde(default)]
    stable_notes: String,
    #[serde(default)]
    preview_notes: String,
    #[serde(default)]
    stable_bytes: Option<u64>,
    #[serde(default)]
    preview_bytes: Option<u64>,
}

// Release descriptions are untrusted. Keep a bounded, inert, readable text excerpt.
fn plain_notes(body: &str) -> String {
    let mut notes = String::new();
    for line in body.lines() {
        let line = line.trim().trim_start_matches('#').trim_start();
        let line = line.replace("**", "").replace('`', "");
        if notes.len() + line.len() > 8192 {
            let space = 8192usize.saturating_sub(notes.len());
            notes.extend(
                line[..line.floor_char_boundary(space)]
                    .chars()
                    .filter(|c| !c.is_control()),
            );
            notes.push_str("\r\n…");
            break;
        }
        notes.extend(line.chars().filter(|c| !c.is_control()));
        notes.push_str("\r\n");
    }
    notes.trim().to_owned()
}

impl Latest {
    fn include(&mut self, release: Release) {
        let Some(tag) = release.tag_name.strip_prefix('v').filter(|s| s.len() <= 64) else {
            return;
        };
        let Ok(v) = Version::parse(tag) else { return };
        if release.draft || !v.build.is_empty() || release.prerelease == v.pre.is_empty() {
            return;
        }
        let size = |suffix: &str| {
            let name = format!("ExileChecker-{tag}{suffix}");
            release
                .assets
                .iter()
                .find(|a| a.state == "uploaded" && a.size > 0 && a.name == name)
                .map(|a| a.size)
        };
        let Some(bytes) = size("-windows-x64.zip") else {
            return;
        };
        let Some(manifest) = size(".sha256") else {
            return;
        };
        let signed =
            (size(".sha256.sig") == Some(64) && manifest <= 1024 && bytes <= download::MAX_BYTES)
                .then_some(bytes);
        if !release.prerelease && self.stable.as_ref().is_none_or(|old| v > *old) {
            self.stable_bytes = signed;
            self.stable = Some(v.clone());
            self.stable_notes = plain_notes(release.body.as_deref().unwrap_or_default());
        }
        if self.preview.as_ref().is_none_or(|old| v > *old) {
            self.preview_bytes = signed;
            self.preview = Some(v);
            self.preview_notes = plain_notes(release.body.as_deref().unwrap_or_default());
        }
    }

    fn version(&self, channel: Channel) -> Option<&Version> {
        match channel {
            Channel::Stable => self.stable.as_ref(),
            Channel::Preview => self.preview.as_ref(),
        }
    }
}

type Check = Result<Latest, &'static str>;
fn fetch() -> Check {
    let agent = crate::market::agent();
    let mut latest = Latest::default();
    // Bound pagination and response sizes. An incomplete list cannot establish freshness.
    for page in 1..=5 {
        let mut response = agent
            .get(format!("{API}?per_page=100&page={page}"))
            .header("Accept", "application/vnd.github+json")
            .call()
            .map_err(|_| "GitHub unavailable")?;
        match response.status().as_u16() {
            200 => {}
            403 | 429 => return Err("GitHub limit reached · try later"),
            _ => return Err("GitHub unavailable"),
        }
        let bytes = response
            .body_mut()
            .with_config()
            .limit(2 * 1024 * 1024)
            .read_to_vec()
            .map_err(|_| "Could not read releases")?;
        let rows: Vec<Release> =
            serde_json::from_slice(&bytes).map_err(|_| "Invalid release information")?;
        for release in rows {
            latest.include(release);
        }
        let more = response
            .headers()
            .get("link")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| s.contains("rel=\"next\""));
        if !more {
            return Ok(latest);
        }
    }
    Err("Release list incomplete")
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Notifications {
    muted: bool,
    skipped: Option<Version>,
    announced: Option<Version>,
    remind: Option<(Version, u64)>,
}

#[derive(Default, Serialize, Deserialize)]
struct State {
    #[serde(default)]
    notifications: Notifications,
    manual_only: bool,
    channel: Option<Channel>,
    attempted: u64,
    latest: Option<Latest>,
}

impl State {
    fn remaining(&self, time: u64) -> u64 {
        if self.attempted == 0 || time < self.attempted {
            0
        } else {
            DAY.saturating_sub(time - self.attempted)
        }
    }
}

pub struct Updates {
    dir: PathBuf,
    state: State,
    pending: Option<mpsc::Receiver<Check>>,
    failure: Option<&'static str>,
}

impl Updates {
    pub fn open(dir: &Path) -> Self {
        let state = bounded_read(&dir.join("updates.json"), 65536)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            dir: dir.to_owned(),
            state,
            pending: None,
            failure: None,
        }
    }

    fn save(&self) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join("updates.tmp");
        fs::write(&tmp, serde_json::to_vec(&self.state)?)?;
        fs::rename(tmp, self.dir.join("updates.json"))
    }

    pub fn channel(&self) -> Channel {
        self.state
            .channel
            .unwrap_or(if env!("CARGO_PKG_VERSION_PRE").is_empty() {
                Channel::Stable
            } else {
                Channel::Preview
            })
    }
    pub fn automatic(&self) -> bool {
        !self.state.manual_only
    }

    pub fn published(&self) -> Option<(&Version, &str)> {
        let latest = self.state.latest.as_ref()?;
        let channel = self.channel();
        let notes = match channel {
            Channel::Stable => &latest.stable_notes,
            Channel::Preview => &latest.preview_notes,
        };
        Some((latest.version(channel)?, notes))
    }

    pub fn available(&self) -> Option<&Version> {
        let (version, _) = self.published()?;
        version
            .cmp_precedence(&Version::parse(INSTALLED).unwrap())
            .is_gt()
            .then_some(version)
    }

    pub fn package(&self) -> Option<download::Package> {
        let version = self.available()?.clone();
        let latest = self.state.latest.as_ref()?;
        let bytes = match self.channel() {
            Channel::Stable => latest.stable_bytes,
            Channel::Preview => latest.preview_bytes,
        }?;
        download::Package::new(version, bytes, self.dir.join("updates"))
    }

    pub fn alerts(&self) -> bool {
        !self.state.notifications.muted
    }
    pub fn skipped(&self) -> bool {
        self.available()
            .is_some_and(|v| self.state.notifications.skipped.as_ref() == Some(v))
    }
    pub fn alert_delay(&self, time: u64) -> Option<u64> {
        let v = self.available()?;
        let n = &self.state.notifications;
        if n.muted || self.skipped() {
            return None;
        }
        if let Some((version, until)) = &n.remind
            && version == v
        {
            return Some(until.saturating_sub(time).min(4 * 3600));
        }
        (n.announced.as_ref() != Some(v)).then_some(0)
    }

    pub fn preference(&mut self, choice: Choice) -> io::Result<()> {
        let n = &mut self.state.notifications;
        let old = n.clone();
        match choice {
            Choice::Toggle => n.muted = !n.muted,
            Choice::Announced(v) => {
                n.announced = Some(v);
                n.remind = None;
            }
            Choice::Later(v) => {
                n.skipped = None;
                n.remind = Some((v, now() + 4 * 3600));
            }
            Choice::Skip(v) => {
                n.remind = None;
                n.skipped = Some(v);
            }
            Choice::Restore => {
                n.skipped = None;
                n.announced = None;
            }
        }
        if let Err(e) = self.save() {
            self.state.notifications = old;
            return Err(e);
        }
        Ok(())
    }
    pub fn configure(&mut self, auto: bool, channel: Option<Channel>) -> io::Result<()> {
        let old = (self.state.manual_only, self.state.channel);
        self.state.manual_only = !auto;
        if channel.is_some() {
            self.state.channel = channel;
        }
        if let Err(e) = self.save() {
            (self.state.manual_only, self.state.channel) = old;
            return Err(e);
        }
        Ok(())
    }

    pub fn due_in(&self) -> u64 {
        self.state.remaining(now())
    }
    pub fn checking(&self) -> bool {
        self.pending.is_some()
    }
    pub fn status(&self) -> String {
        if self.checking() {
            return "Checking GitHub…".into();
        }
        if let Some(reason) = self.failure {
            return reason.into();
        }
        let Some(latest) = &self.state.latest else {
            return if self.state.attempted == 0 {
                "Not checked yet"
            } else {
                "Last check failed · try again"
            }
            .into();
        };
        let Some(v) = latest.version(self.channel()) else {
            return "No releases on this channel".into();
        };
        match v.cmp_precedence(&Version::parse(INSTALLED).unwrap()) {
            std::cmp::Ordering::Greater => format!("Update available · v{v}"),
            std::cmp::Ordering::Equal => "Up to date".into(),
            std::cmp::Ordering::Less => format!("Ahead of published v{v}"),
        }
    }

    pub fn request(&mut self, hwnd: isize, manual: bool) {
        if self.checking() || (!manual && (!self.automatic() || self.due_in() != 0)) {
            return;
        }
        self.state.attempted = now();
        self.state.latest = None;
        self.failure = None;
        // Record the attempt before starting so restarting while offline does not poll repeatedly.
        if self.save().is_err() && !manual {
            self.failure = Some("Cannot save update settings");
            return;
        }
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("release-check".into())
            .spawn(move || {
                let result = fetch();
                if tx.send(result).is_ok() {
                    // No pointers cross the window queue. A closed tray can discard this signal.
                    unsafe {
                        PostMessageW(hwnd as _, READY, 0, 0);
                    }
                }
            });
        if worker.is_ok() {
            self.pending = Some(rx)
        } else {
            self.failure = Some("Could not start check")
        }
    }

    pub fn collect(&mut self) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => self.failure = Some("Check interrupted"),
            Ok(Err(reason)) => self.failure = Some(reason),
            Ok(Ok(latest)) => self.state.latest = Some(latest),
        }
        self.pending = None;
        if self.save().is_err() {
            self.failure = Some("Cannot save update settings");
        }
    }
}

pub enum Choice {
    Toggle,
    Announced(Version),
    Later(Version),
    Skip(Version),
    Restore,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(version: &str) -> Release {
        Release {
            body: Some(format!("## Changes\n**{version}**")),
            draft: false,
            prerelease: version.contains('-'),
            tag_name: format!("v{version}"),
            assets: ["-windows-x64.zip", ".sha256"]
                .map(|suffix| Asset {
                    name: format!("ExileChecker-{version}{suffix}"),
                    state: "uploaded".into(),
                    size: 123,
                })
                .into(),
        }
    }

    #[test]
    fn signed_asset_eligibility_follows_the_selected_release() {
        let mut u = Updates::open(Path::new("../../target/unused-check-state"));
        let mut latest = Latest::default();
        let mut signed = release("9999.0.0");
        signed.assets.push(Asset {
            name: "ExileChecker-9999.0.0.sha256.sig".into(),
            size: 64,
            state: "uploaded".into(),
        });
        latest.include(signed);
        latest.include(release("9999.0.1-dev.1"));
        u.state.latest = Some(latest);
        u.state.channel = Some(Channel::Stable);
        assert!(u.package().is_some());
        u.state.channel = Some(Channel::Preview);
        assert!(u.published().is_some() && u.package().is_none());
    }

    #[test]
    fn notes_are_bounded_plain_text_and_follow_the_selected_version() {
        assert_eq!(plain_notes("## New\n**Hello**\0"), "New\r\nHello");
        let long = plain_notes(&"★".repeat(9000));
        assert!(long.len() <= 8200 && long.ends_with('…'));
        let mut latest = Latest::default();
        latest.include(release("3.0.0-dev.10"));
        latest.include(release("2.0.0"));
        latest.include(release("3.0.0-dev.2"));
        assert_eq!(latest.stable_notes, "Changes\r\n2.0.0");
        assert_eq!(latest.preview_notes, "Changes\r\n3.0.0-dev.10");
    }

    #[test]
    fn reminders_skip_and_mute_persist_without_hiding_future_versions() {
        let dir = std::env::temp_dir().join(format!("ec-alerts-{}-{}", std::process::id(), now()));
        fs::create_dir(&dir).unwrap();
        let mut u = Updates::open(&dir);
        let mut latest = Latest::default();
        latest.include(release("9999.0.0"));
        u.state.latest = Some(latest);
        let version = u.available().unwrap().clone();
        assert_eq!(u.alert_delay(now()), Some(0));
        u.preference(Choice::Announced(version.clone())).unwrap();
        assert_eq!(u.alert_delay(now()), None);
        u.preference(Choice::Later(version.clone())).unwrap();
        let mut u = Updates::open(&dir);
        let until = u.state.notifications.remind.as_ref().unwrap().1;
        assert_eq!(u.alert_delay(until - 1), Some(1));
        assert_eq!(u.alert_delay(until), Some(0));
        u.preference(Choice::Skip(version.clone())).unwrap();
        let mut u = Updates::open(&dir);
        assert_eq!(u.alert_delay(until), None);
        u.preference(Choice::Restore).unwrap();
        assert_eq!(u.alert_delay(now()), Some(0));
        u.preference(Choice::Skip(version)).unwrap();
        u.state
            .latest
            .as_mut()
            .unwrap()
            .include(release("9999.0.1"));
        assert_eq!(u.alert_delay(now()), Some(0));
        u.preference(Choice::Toggle).unwrap();
        assert_eq!(Updates::open(&dir).alert_delay(now()), None);
        fs::remove_file(dir.join("updates.json")).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn old_cache_and_no_update_do_not_raise_alerts() {
        let mut u = Updates::open(Path::new("../../target/unused-check-state"));
        u.state = serde_json::from_str(
            r#"{"manual_only":true,"attempted":1,"latest":{"stable":"0.0.1","preview":"0.0.1"}}"#,
        )
        .unwrap();
        assert!(u.alerts() && !u.automatic());
        assert_eq!(u.alert_delay(now()), None);
        assert_eq!(u.published().unwrap().1, "");
    }

    #[test]
    fn channels_use_semantic_order_instead_of_dates_or_text() {
        let mut latest = Latest::default();
        for v in ["1.2.0-dev.14.10", "1.1.0", "1.2.0-dev.14.9", "1.0.0"] {
            latest.include(release(v));
        }
        assert_eq!(
            latest.version(Channel::Stable).unwrap().to_string(),
            "1.1.0"
        );
        assert_eq!(
            latest.version(Channel::Preview).unwrap().to_string(),
            "1.2.0-dev.14.10"
        );
        latest.include(release("1.2.0"));
        assert_eq!(latest.stable, latest.preview);
    }

    #[test]
    fn incomplete_draft_and_malformed_releases_are_ignored() {
        let mut latest = Latest::default();
        for tag in ["bad", "1.0", "1.0.0-dev.01", "1.2.0+build"] {
            latest.include(release(tag));
        }
        for i in 0..6 {
            let mut r = release("1.2.0");
            match i {
                0 => r.draft = true,
                1 => r.prerelease = true,
                2 => r.assets.truncate(1),
                3 => r.assets[0].state = "new".into(),
                4 => r.assets[1].size = 0,
                _ => r.assets[0].name = "Other.exe".into(),
            }
            latest.include(r);
        }
        assert!(latest.preview.is_none() && latest.stable.is_none());
    }

    #[test]
    fn daily_schedule_handles_restart_and_clock_changes() {
        let s = State {
            attempted: 100,
            ..Default::default()
        };
        assert_eq!(State::default().remaining(50), 0);
        assert_eq!(s.remaining(99), 0);
        assert_eq!(s.remaining(100), DAY);
        assert_eq!(s.remaining(99 + DAY), 1);
        assert_eq!(s.remaining(100 + DAY), 0);
    }

    #[test]
    fn preferences_and_results_survive_restart_without_an_extra_request() {
        let dir =
            std::env::temp_dir().join(format!("ec-update-test-{}-{}", std::process::id(), now()));
        fs::create_dir(&dir).unwrap();
        let mut checks = Updates::open(&dir);
        assert!(checks.automatic());
        assert_eq!(
            checks.channel() == Channel::Preview,
            !env!("CARGO_PKG_VERSION_PRE").is_empty()
        );
        checks.configure(false, Some(Channel::Stable)).unwrap();
        checks.request(0, false);
        assert!(!checks.checking());
        let (tx, rx) = mpsc::channel();
        checks.pending = Some(rx);
        checks.state.attempted = now();
        checks.request(0, true);
        let mut latest = Latest::default();
        latest.include(release("9999.1.0-dev.1"));
        tx.send(Ok(latest)).unwrap();
        checks.collect();
        let mut reopened = Updates::open(&dir);
        assert!(!reopened.automatic());
        assert_eq!(reopened.status(), "No releases on this channel");
        reopened.configure(true, Some(Channel::Preview)).unwrap();
        reopened.request(0, false);
        assert_eq!(reopened.status(), "Update available · v9999.1.0-dev.1");
        fs::remove_file(dir.join("updates.json")).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn installed_or_older_version_is_never_an_update() {
        let mut checks = Updates::open(Path::new("../../target/unused-check-state"));
        checks.state.channel = Some(Channel::Preview);
        let mut latest = Latest::default();
        latest.include(release("0.0.1"));
        checks.state.latest = Some(latest);
        assert!(checks.status().starts_with("Ahead"));
        checks
            .state
            .latest
            .as_mut()
            .unwrap()
            .include(release(INSTALLED));
        assert_eq!(checks.status(), "Up to date");
    }

    #[test]
    #[ignore = "contacts the public GitHub releases API"]
    fn github_metadata_only() {
        let latest = fetch().unwrap();
        println!("Stable {:?}, Preview {:?}", latest.stable, latest.preview);
        assert!(latest.preview.is_some());
        assert!(!latest.preview_notes.is_empty());
    }
}
