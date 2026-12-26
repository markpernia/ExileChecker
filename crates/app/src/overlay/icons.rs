//! Optional local item artwork. Only exact catalog filenames are accepted.
//! Decode through Windows once, outside the paint path. No downloads.
use std::{collections::BTreeMap, io::Read, path::Path};
use windows::Win32::{Graphics::Imaging::*, System::Com::*};
pub(super) struct Icon {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}
type Icons = BTreeMap<String, Icon>;
thread_local! {pub(super) static ICONS:Icons=std::env::current_exe().ok().and_then(|p|p.parent().map(|dir|load(&dir.join("icons")))).unwrap_or_default();}
pub fn init() {
    ICONS.with(|_| ());
}

fn decode(factory: &IWICImagingFactory, data: &[u8]) -> Option<Icon> {
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    // The WIC stream borrows data until all codec objects drop in this scope.
    unsafe {
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(data).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height).ok()?;
        if !(1..=512).contains(&width) || !(1..=512).contains(&height) {
            return None;
        }
        let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &frame).ok()?;
        let mut pixels = vec![0; (width * height * 4) as usize];
        source
            .CopyPixels(std::ptr::null(), 4 * width, &mut pixels)
            .ok()?;
        Some(Icon {
            width,
            height,
            pixels,
        })
    }
}
pub(super) fn key(name: &str) -> String {
    name.split(" (Level ")
        .next()
        .unwrap_or(name)
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
// Only these currency families share artwork. Some exports list the
// unmarked Regal and Transmutation artwork under the Greater name.
pub(super) fn resolve<'a>(icons: &'a Icons, name: &str) -> Option<(&'a Icon, &'static str)> {
    let exact = key(name);
    let (base, tier) = if let Some(base) = exact.strip_prefix("greater") {
        (base, "II")
    } else if let Some(base) = exact.strip_prefix("perfect") {
        (base, "III")
    } else {
        (exact.as_str(), "")
    };
    let fallback = match base {
        "regalorb" => "greaterregalorb",
        "orboftransmutation" => "greaterorboftransmutation",
        "exaltedorb" | "chaosorb" | "orbofaugmentation" => base,
        // Jeweller's Orbs have distinct artwork for each tier.
        "jewellersorb" => return icons.get(&exact).map(|icon| (icon, tier)),
        _ => return icons.get(&exact).map(|icon| (icon, "")),
    };
    icons
        .get(base)
        .or_else(|| icons.get(&exact))
        .or_else(|| icons.get(fallback))
        .map(|icon| (icon, tier))
}

#[test]
fn currency_tiers_only() {
    let mut icons = Icons::new();
    for name in [
        "Exalted Orb",
        "Greater Regal Orb",
        "Greater Vision Rune",
        "Perfect Flux",
        "Greater Jeweller's Orb",
    ] {
        icons.insert(
            key(name),
            Icon {
                width: 1,
                height: 1,
                pixels: vec![0; 4],
            },
        );
    }
    for (name, source, tier) in [
        ("Exalted Orb", "Exalted Orb", ""),
        ("Greater Exalted Orb (Level 20)", "Exalted Orb", "II"),
        ("Perfect Exalted Orb", "Exalted Orb", "III"),
        ("Regal Orb", "Greater Regal Orb", ""),
        ("Perfect Regal Orb", "Greater Regal Orb", "III"),
        ("Greater Vision Rune", "Greater Vision Rune", ""),
        ("Perfect Flux", "Perfect Flux", ""),
        ("Greater Jeweller's Orb", "Greater Jeweller's Orb", "II"),
    ] {
        let (icon, badge) = resolve(&icons, name).unwrap();
        assert!(std::ptr::eq(icon, &icons[&key(source)]));
        assert_eq!(badge, tier);
    }
    assert!(resolve(&icons, "Vision Rune").is_none());
}

fn load(dir: &Path) -> Icons {
    let mut icons = Icons::new();
    let Ok(files) = dir.read_dir() else {
        return icons;
    };
    let mut names: std::collections::BTreeSet<_> = crate::planner::recipes()
        .iter()
        .map(|r| key(r.reward))
        .collect();
    names.extend(["divineorb".into(), "exaltedorb".into()]);
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return icons;
        }
        if let Ok(factory) = CoCreateInstance::<_, IWICImagingFactory>(
            &CLSID_WICImagingFactory,
            None,
            CLSCTX_INPROC_SERVER,
        ) {
            let mut remaining = 12 * 1024 * 1024;
            for file in files.take(1024).flatten() {
                let path = file.path();
                if !path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
                    || !file.file_type().is_ok_and(|t| t.is_file())
                {
                    continue;
                }
                let name = key(path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default());
                if !names.contains(&name) {
                    continue;
                }
                let Ok(input) = std::fs::File::open(&path) else {
                    continue;
                };
                let mut bytes = Vec::new();
                if input.take(524289).read_to_end(&mut bytes).is_err() || bytes.len() > 524288 {
                    continue;
                }
                if let Some(icon) = decode(&factory, &bytes)
                    && icon.pixels.len() <= remaining
                {
                    remaining -= icon.pixels.len();
                    names.remove(&name);
                    icons.insert(name, icon);
                }
            }
        }
        CoUninitialize();
    }
    icons
}
#[test]
fn png_local() {
    let dir = std::env::temp_dir().join(format!("rr-icons-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // 1x1 PNG for codec and filename checks.
    let bytes = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 4,
        0, 0, 0, 181, 28, 12, 2, 0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 100, 248, 15, 0, 1, 5,
        1, 1, 39, 24, 227, 102, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    for (name, data) in [
        ("Divine_Orb.png", &bytes[..]),
        ("exalted-orb.png", &bytes[..8]),
        ("Unknown.png", &bytes[..]),
    ] {
        std::fs::write(dir.join(name), data).unwrap();
    }
    let icons = load(&dir);
    assert_eq!(icons.len(), 1);
    assert_eq!(icons["divineorb"].pixels.len(), 4);
    for name in ["Divine_Orb.png", "exalted-orb.png", "Unknown.png"] {
        std::fs::remove_file(dir.join(name)).unwrap();
    }
    std::fs::remove_dir(dir).unwrap();
}
