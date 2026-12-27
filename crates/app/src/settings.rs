use crate::planner::{self, Preferences};
pub(crate) fn bounded_read(path: &std::path::Path, limit: usize) -> io::Result<Vec<u8>> {
    use std::io::Read;
    let input = fs::File::open(path)?;
    let mut bytes = Vec::new();
    input.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "ExileChecker settings or cache too large",
        ));
    }
    Ok(bytes)
}
use std::{
    fs, io,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shortcut {
    #[default]
    Left,
    Middle,
    F8,
}
impl Shortcut {
    pub const ALL: [Self; 3] = [Self::Left, Self::Middle, Self::F8];
    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "Ctrl + Alt + Left Click",
            Self::Middle => "Ctrl + Middle Click",
            Self::F8 => "Ctrl + F8",
        }
    }
}
pub struct Settings {
    pub display: Display,
    pub shortcut: Shortcut,
    pub planner: Preferences,
    pub(crate) dir: PathBuf,
    pub diagnostics: bool,
    pub hide_on_release: bool,
}

impl Settings {
    pub fn load(dir: PathBuf) -> io::Result<Self> {
        let mut settings = Self {
            display: Display::load(&dir),
            dir,
            diagnostics: false,
            planner: Preferences::default(),
            hide_on_release: false,
            shortcut: Shortcut::default(),
        };
        let raw = match bounded_read(&settings.dir.join("settings.toml"), 65536) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(settings),
            result => String::from_utf8(result?)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?,
        };
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid ExileChecker settings.toml. See README for supported shortcuts.",
            )
        };
        let mut lines = raw.trim().lines();
        settings.diagnostics = match lines.next() {
            Some("diagnostics = true") => true,
            Some("diagnostics = false") => false,
            _ => return Err(invalid()),
        };
        if let Some(line) = lines.next() {
            settings.shortcut = Shortcut::ALL
                .into_iter()
                .find(|k| {
                    line == format!("shortcut = \"{}\"", k.label())
                        || (*k == Shortcut::Left && line == "shortcut = \"Ctrl + Left Click\"")
                })
                .ok_or_else(invalid)?;
        }
        if let Some(line) = lines.next() {
            settings.hide_on_release = match line {
                "hide_on_release = true" => true,
                "hide_on_release = false" => false,
                _ => return Err(invalid()),
            };
        }
        if let Some(line) = lines.next() {
            settings.planner.names_only = match line {
                "names_only = true" => true,
                "names_only = false" => false,
                _ => return Err(invalid()),
            };
            let list = lines
                .next()
                .and_then(|s| s.strip_prefix("targets = ["))
                .and_then(|s| s.strip_suffix(']'))
                .ok_or_else(invalid)?;
            settings.planner.targets.clear();
            if !list.is_empty() {
                for item in list.split(", ") {
                    let label = item
                        .strip_prefix('"')
                        .and_then(|s| s.strip_suffix('"'))
                        .ok_or_else(invalid)?;
                    let label = match label {
                        "3× Greater Exalted Orb (Level 20)" => "3× Greater Exalted Orb",
                        other => other,
                    };
                    if !planner::recipes().iter().any(|r| r.label == label) {
                        return Err(invalid());
                    }
                    settings.planner.targets.insert(label.to_owned());
                }
            }
        }
        if lines.next().is_some() {
            return Err(invalid());
        }
        Ok(settings)
    }

    pub fn toggle(&mut self) -> io::Result<()> {
        self.save(!self.diagnostics, self.shortcut)
    }
    pub fn save(&mut self, diagnostics: bool, shortcut: Shortcut) -> io::Result<()> {
        self.persist(diagnostics, shortcut, self.hide_on_release)
    }
    pub fn toggle_release(&mut self) -> io::Result<()> {
        self.persist(self.diagnostics, self.shortcut, !self.hide_on_release)
    }
    pub fn update_planner(&mut self, preferences: Preferences) -> io::Result<()> {
        let old = std::mem::replace(&mut self.planner, preferences);
        if let Err(e) = self.save(self.diagnostics, self.shortcut) {
            self.planner = old;
            return Err(e);
        }
        Ok(())
    }
    fn persist(
        &mut self,
        diagnostics: bool,
        shortcut: Shortcut,
        hide_on_release: bool,
    ) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join("settings.tmp");
        let targets = self
            .planner
            .targets
            .iter()
            .map(|name| format!("\"{name}\""))
            .collect::<Vec<_>>()
            .join(", ");
        let names_only = self.planner.names_only;
        fs::write(
            &tmp,
            format!(
                "diagnostics = {diagnostics}\nshortcut = \"{}\"\nhide_on_release = {hide_on_release}\nnames_only = {names_only}\ntargets = [{targets}]\n",
                shortcut.label()
            ),
        )?;
        fs::rename(tmp, self.dir.join("settings.toml"))?;
        self.diagnostics = diagnostics;
        self.shortcut = shortcut;
        self.hide_on_release = hide_on_release;
        Ok(())
    }
    pub fn log(&self, event: &'static str) -> io::Result<()> {
        use io::Write;
        if !self.diagnostics {
            return Ok(());
        }
        let path = self.dir.join("events.log");
        let append = fs::metadata(&path).is_ok_and(|m| m.len() < 64 * 1024);
        let mut file = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(append)
            .truncate(!append)
            .open(path)?;
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        writeln!(file, "{} {event}", time.as_secs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("rr-{}-{name}", std::process::id()))
    }
    #[test]
    fn legacy_settings_and_shortcuts() {
        let path = dir("upgrade");
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("settings.toml"), "diagnostics = true\n").unwrap();
        let mut s = Settings::load(path.clone()).unwrap();
        assert_eq!(s.shortcut, Shortcut::Left);
        fs::write(
            path.join("settings.toml"),
            "diagnostics = true\nshortcut = \"Ctrl + Left Click\"\n",
        )
        .unwrap();
        assert_eq!(
            Settings::load(path.clone()).unwrap().shortcut.label(),
            "Ctrl + Alt + Left Click"
        );
        assert!(!s.hide_on_release);
        s.toggle_release().unwrap();
        for key in Shortcut::ALL {
            s.save(true, key).unwrap();
            let loaded = Settings::load(path.clone()).unwrap();
            assert_eq!(loaded.shortcut, key);
            assert!(loaded.hide_on_release && loaded.diagnostics);
        }
        fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn default_is_private() {
        let s = Settings::load(dir("private")).unwrap();
        assert!(!s.diagnostics);
        s.log("start").unwrap();
        assert!(!s.dir.exists());
    }
    #[test]
    fn settings_round_trip_and_log_rollover() {
        let path = dir("roundtrip");
        let mut s = Settings::load(path.clone()).unwrap();
        s.toggle().unwrap();
        assert!(Settings::load(path.clone()).unwrap().diagnostics);
        fs::write(path.join("events.log"), vec![0; 65536]).unwrap();
        s.log("start").unwrap();
        assert!(
            fs::read_to_string(path.join("events.log"))
                .unwrap()
                .ends_with(" start\n")
        );
        s.toggle().unwrap();
        assert!(!Settings::load(path.clone()).unwrap().diagnostics);
        fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn malformed_settings_are_preserved() {
        let path = dir("invalid");
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("settings.toml"), "oops").unwrap();
        assert!(Settings::load(path.clone()).is_err());
        assert_eq!(
            fs::read_to_string(path.join("settings.toml")).unwrap(),
            "oops"
        );
        fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn failed_save_does_not_change_state() {
        let path = dir("blocked");
        let mut s = Settings::load(path.clone()).unwrap();
        fs::write(&path, "blocked").unwrap();
        assert!(s.toggle().is_err());
        assert!(!s.diagnostics);
        fs::remove_file(path).unwrap();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Display {
    // Missing in v1.1.2 settings. Keep the existing assistant enabled on upgrade.
    pub runes_disabled: bool,
    pub inspect_items: bool,
    pub live_asks: bool,
    pub timing: usize,
    pub detailed: bool,
    pub opacity: usize,
    pub scale: usize,
    pub position: usize,
    // Inspector's top-left corner as fractions of the game client (0..=65535).
    pub inspector_origin: Option<[u16; 2]>,
    pub danger: usize,
    pub language: usize,
    pub pin_key: usize,
    pub dismiss_key: usize,
    pub show_settings: bool,
    pub minimize: bool,
}
impl Display {
    pub fn load(dir: &std::path::Path) -> Self {
        let path = dir.join("display.json");
        bounded_read(&path, 4096)
            .ok()
            .and_then(|b| serde_json::from_slice::<Self>(&b).ok())
            .filter(|s| {
                s.timing < 4
                    && s.opacity < 4
                    && s.scale < 5
                    && s.position < 3
                    && s.danger < 4
                    && s.language < 2
                    && s.pin_key < 3
                    && s.dismiss_key < 3
            })
            .unwrap_or_default()
    }
    pub fn save(self, dir: &std::path::Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let tmp = dir.join("display.tmp");
        fs::write(&tmp, serde_json::to_vec(&self)?)?;
        fs::rename(tmp, dir.join("display.json"))
    }
    pub fn alpha(self) -> u8 {
        [238, 255, 217, 191][self.opacity]
    }
    pub fn percent(self) -> i32 {
        [100, 85, 95, 110, 125][self.scale]
    }
}
#[test]
fn display_roundtrip() {
    let dir = std::env::temp_dir().join(format!("rr-display-{}", std::process::id()));
    let ui = Display {
        scale: 4,
        position: 2,
        inspector_origin: Some([12345, 60000]),
        pin_key: 1,
        ..Default::default()
    };
    ui.save(&dir).unwrap();
    assert_eq!(Display::load(&dir), ui);
    Display { scale: 7, ..ui }.save(&dir).unwrap();
    assert_eq!(Display::load(&dir), Display::default());
    fs::remove_file(dir.join("display.json")).unwrap();
    fs::remove_dir(dir).unwrap();
}
