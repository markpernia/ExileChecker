//! Windows resources built from the package version and original tray motif.
use std::{env, fs, path::PathBuf, process::Command};

fn icon() -> Vec<u8> {
    let sizes = [16u32, 32, 48, 64, 128];
    let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut images = Vec::new();
    for size in sizes {
        let start = images.len();
        let stride = size.div_ceil(32) * 4;
        for v in [
            40,
            size,
            2 * size,
            0x00200001,
            0,
            size * size * 4,
            0,
            0,
            0,
            0,
        ] {
            images.extend(v.to_le_bytes());
        }
        let mut mask = vec![0u8; (stride * size) as usize];
        for y in 0..size {
            for x in 0..size {
                let dx = (2 * x + 1).abs_diff(size) * 100 / size;
                let dy = (2 * y + 1).abs_diff(size) * 100 / size;
                let d = dx + dy;
                let pixel = if d > 100 {
                    mask[(y * stride + x / 8) as usize] |= 128 >> (x % 8);
                    0u32
                } else if (72..=93).contains(&d) || dx <= 7 || d <= 24 {
                    if y >= size / 2 {
                        0xffffe5a0
                    } else {
                        0xffd89e4a
                    }
                } else {
                    0xff241d16
                };
                images.extend(pixel.to_le_bytes());
            }
        }
        images.extend(mask);
        ico.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend(((images.len() - start) as u32).to_le_bytes());
        ico.extend(((6 + 16 * sizes.len() + start) as u32).to_le_bytes());
    }
    ico.extend(images);
    ico
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let version = env!("CARGO_PKG_VERSION");
    // Windows requires numeric FILEVERSION fields even for development builds.
    let numbers = format!(
        "{},{},{}",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH")
    );
    fs::write(out.join("ExileChecker.ico"), icon()).unwrap();
    let script = format!(
        r#"1 ICON "ExileChecker.ico"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004
FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904b0"
  BEGIN
   VALUE "FileDescription", "ExileChecker overlay\0"
   VALUE "ProductName", "ExileChecker\0"
   VALUE "OriginalFilename", "ExileChecker.exe\0"
   VALUE "FileVersion", "{version}\0"
   VALUE "ProductVersion", "{version}\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x409, 1200
 END
END
"#
    );
    fs::write(out.join("app.rc"), script).unwrap();
    let (tool, args, file) = if env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc" {
        ("rc.exe", vec!["/nologo", "/foapp.res", "app.rc"], "app.res")
    } else {
        (
            "x86_64-w64-mingw32-windres.exe",
            vec!["-i", "app.rc", "-o", "app.o", "-O", "coff"],
            "app.o",
        )
    };
    let status = Command::new(tool)
        .current_dir(&out)
        .args(args)
        .status()
        .expect("Windows resource compiler required on PATH");
    assert!(status.success(), "resource compilation failed");
    println!("cargo:rustc-link-arg={}", out.join(file).display());
}
