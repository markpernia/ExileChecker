$ErrorActionPreference = 'Stop'
Push-Location "$PSScriptRoot\.."
$previous = $env:CARGO_ENCODED_RUSTFLAGS
try {
    # Cargo's unit separator keeps Windows paths with spaces intact.
    $flags = @()
    if ($previous) { $flags += $previous }
    elseif ($env:RUSTFLAGS) { $flags += $env:RUSTFLAGS.Trim() -split '\s+' }
    $roots = @($env:USERPROFILE, $env:CARGO_HOME, $env:RUSTUP_HOME, $PWD.Path)
    foreach ($root in $roots) {
        if ($root) {
            $flags += "--remap-path-prefix=$root=/build"
            $flags += "--remap-path-prefix=$($root.Replace('\','/'))=/build"
        }
    }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    cargo build --locked --release
    if ($LASTEXITCODE) {throw 'Build failed'}
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previous
    Pop-Location
}
