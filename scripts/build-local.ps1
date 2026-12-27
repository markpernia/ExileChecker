param([switch]$Test, [switch]$NoInstall)
$ErrorActionPreference = 'Stop'
$previous = $env:RUSTUP_TOOLCHAIN, $env:RUSTFLAGS, $env:PATH, $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER
Push-Location "$PSScriptRoot\.."
try {
    $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'
    $env:RUSTFLAGS = '-C link-self-contained=yes'
    $tools = "$(rustc --print sysroot)\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained"
    $env:PATH = "$PWD\target\llvm-mingw-20261215-ucrt-x86_64\bin;$tools;$env:PATH"
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "$tools\x86_64-w64-mingw32-gcc.exe"
    if ($Test) {
        cargo clippy --locked --all-targets -- -D warnings
        if ($LASTEXITCODE) {throw 'Clippy failed'}
        cargo test --locked
        if ($LASTEXITCODE) {throw 'Tests failed'}
    }
    & "$PSScriptRoot/build-release.ps1"
    if (!$NoInstall) { Copy-Item target/release/ExileChecker.exe ./ExileChecker.exe }
} finally {
    $env:RUSTUP_TOOLCHAIN, $env:RUSTFLAGS, $env:PATH, $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $previous
    Pop-Location
}

