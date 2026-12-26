param([string]$Platform = 'x86_64-pc-windows-msvc', [switch]$Personal)
$ErrorActionPreference = 'Stop'
Push-Location "$PSScriptRoot\.."
try {
    $metadata = cargo metadata --format-version 1 --locked --filter-platform $Platform | ConvertFrom-Json
    if ($LASTEXITCODE) {throw 'Cannot determine license inventory'}
    $version = ($metadata.packages | Where-Object name -eq runerunner).version
    $exe = Get-Item -LiteralPath 'target/release/RuneRunner.exe'
    if ($exe.VersionInfo.ProductVersion -ne $version) {throw 'Version resource mismatch'}
    if ($exe.Length -ge 15MB) {throw 'Release exceeds the size target'}
    & "$PSScriptRoot/check-paths.ps1" -Exe $exe.FullName
    $dir = New-Item -ItemType Directory -Path "target/package-$([Guid]::NewGuid())"
    $components = $metadata.packages | Where-Object source | Sort-Object name,version
    if ($components | Where-Object { !$_.license }) {throw 'Dependency missing license information'}
    $components | ForEach-Object {
        "$($_.name) $($_.version)    $($_.license)    https://crates.io/crates/$($_.name)/$($_.version)"
    } | Set-Content -Encoding utf8 -LiteralPath "$dir/DEPENDENCIES.txt"
    Copy-Item -LiteralPath $exe.FullName,'README.md','REFERENCE-LICENSE.txt','REVIEW.md' -Destination $dir
    New-Item -ItemType Directory -Path "$dir/icons" | Out-Null
    Copy-Item -LiteralPath 'icons/item-names.txt' -Destination "$dir/icons"
    $stem = "RuneRunner-$version"
    if ($Personal) {
        $stem += '-personal'
        $names = Get-Content -LiteralPath 'icons/item-names.txt'
        $icons = @(Get-ChildItem -LiteralPath icons -File -Filter '*.png' |
            Where-Object { !$_.LinkType -and $_.Name -in $names })
        if (!$icons.Count) {throw 'No local catalog icons to include'}
        foreach ($icon in $icons) {
            Copy-Item -LiteralPath $icon.FullName -Destination "$dir/icons"
        }
    }
    $zip = "$stem-windows-x64.zip"
    New-Item -ItemType Directory -Path release -Force | Out-Null
    Compress-Archive -Path "$dir/*" -DestinationPath "release/$zip" -Force
    $archive = [System.IO.Compression.ZipFile]::OpenRead("$PWD/release/$zip")
    try {
        $stream = $archive.GetEntry('RuneRunner.exe').Open()
        try {
            $archived = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash
            if ($archived -ne (Get-FileHash -LiteralPath $exe.FullName).Hash) {throw 'Packaged executable differs'}
        } finally { $stream.Dispose() }
    } finally { $archive.Dispose() }
    $hashes = foreach ($file in @("$dir/RuneRunner.exe","release/$zip")) {
        $digest = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
        "$digest  $(Split-Path -Leaf $file)"
    }
    $hashes | Set-Content -LiteralPath "release/$stem.sha256" -Encoding ascii
    Get-Content -LiteralPath "release/$stem.sha256"
} finally {
    Pop-Location
}
