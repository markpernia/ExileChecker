# Run from the repository root with the GNU build dependencies installed.
$ErrorActionPreference = 'Stop'
$version = (Get-Item target/release/ExileChecker.exe).VersionInfo.ProductVersion
$root = (New-Item -ItemType Directory -Path "target/update-test-$([guid]::NewGuid())").FullName
$source = "$root/source"
$app = "$source/crates/app"
New-Item -ItemType Directory -Path $app | Out-Null
Copy-Item Cargo.toml,Cargo.lock,REFERENCE-LICENSE.txt -Destination $source
Copy-Item crates/app/build.rs,crates/app/Cargo.toml -Destination $app
Copy-Item crates/app/src -Destination $app -Recurse
Expand-Archive -LiteralPath "release/ExileChecker-$version-windows-x64.zip" -DestinationPath "$root/original"
node scripts/update-fixture.mjs $root $version
if ($LASTEXITCODE) {throw 'Cannot sign isolated fixtures'}

# Change only the disposable predecessor. The package under test stays byte-for-byte intact.
$manifest = Get-Content "$app/Cargo.toml" -Raw
if (!$manifest.Contains("version = ""$version""")) {throw 'Build and package the current version first'}
$manifest.Replace("version = ""$version""",'version = "0.0.0-dev.0"') |
    Set-Content "$app/Cargo.toml" -Encoding utf8 -NoNewline
$file = "$app/src/updates/download.rs"
$code = Get-Content $file -Raw
$fetch = '|url| get(&agent, url),'
if (!$code.Contains($fetch)) {throw 'Review fixture transport for updated downloader'}
$code.Replace($fetch, '|url| File::open(self.dir.join("fixture").join(url.rsplit(''/'').next().unwrap())).map_err(|_| NETWORK),') |
    Set-Content $file -Encoding utf8 -NoNewline

$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'
$env:RUSTFLAGS = '-C link-self-contained=yes'
$tools = "$(rustc --print sysroot)\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained"
$env:PATH = "$PWD\target\llvm-mingw-20261215-ucrt-x86_64\bin;$tools;$env:PATH"
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "$tools\x86_64-w64-mingw32-gcc.exe"
cargo build --offline --manifest-path "$source/Cargo.toml" --target-dir target/update-test-build
if ($LASTEXITCODE) {throw 'Isolated predecessor build failed'}
Copy-Item target/update-test-build/debug/ExileChecker.exe "$root/previous.exe"
Write-Output $root
