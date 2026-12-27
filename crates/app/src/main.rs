#![windows_subsystem = "windows"]
mod app;
mod capture;
mod game;
mod input;
mod inspector;
mod item;
mod overlay;
mod runes;
mod settings;
mod trade;
mod tray;
mod updates;

fn run() -> std::io::Result<()> {
    if updates::download::install::helper()? {
        return Ok(());
    }
    let Some(_instance) = tray::Instance::acquire("Local\\ExileChecker.Tray.v1")? else {
        return Ok(());
    };
    let dir = std::env::var_os("LOCALAPPDATA")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| std::io::Error::other("LOCALAPPDATA unavailable"))?;
    let mut settings =
        settings::Settings::load(std::path::PathBuf::from(dir).join("ExileChecker"))?;
    settings.log("started")?;
    tray::run(&mut settings)?;
    settings.log("stopped")
}

fn main() {
    if let Err(e) = run()
        && !updates::download::install::restarting()
    {
        tray::error(&e);
    }
}
mod market;
mod planner;
mod recognition;
mod reward_text;
mod vision;
