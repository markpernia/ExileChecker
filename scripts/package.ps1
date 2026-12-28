param([string]$Platform = 'x86_64-pc-windows-msvc')
$ErrorActionPreference = 'Stop'
Push-Location "$PSScriptRoot\.."
try {
    $metadata = cargo metadata --format-version 1 --locked --filter-platform $Platform | ConvertFrom-Json
    if ($LASTEXITCODE) {throw 'Cannot determine license inventory'}
    $version = ($metadata.packages | Where-Object name -eq exilechecker).version
    if (!$version -or !(Get-Content -LiteralPath 'REVIEW.md' -First 1).StartsWith("# ExileChecker $version ")) {
        throw 'Update REVIEW.md to match the ExileChecker package version'
    }
    $notes = "release-notes/v$version.md"
    if (!(Test-Path -LiteralPath $notes -PathType Leaf) -or [string]::IsNullOrWhiteSpace((Get-Content -LiteralPath $notes -Raw))) {
        throw "Write release notes in $notes before packaging"
    }
    $exe = Get-Item -LiteralPath 'target/release/ExileChecker.exe'
    if ($exe.VersionInfo.ProductVersion -ne $version) {throw 'Version resource mismatch'}
    if ($exe.Length -ge 15MB) {throw 'Release exceeds the size target'}
    & "$PSScriptRoot/check-paths.ps1" -Exe $exe.FullName
    $dir = New-Item -ItemType Directory -Path "target/package-$([Guid]::NewGuid())"
    $components = $metadata.packages | Where-Object source | Sort-Object name,version
    if ($components | Where-Object { !$_.license }) {throw 'Dependency missing license information'}
    $components | ForEach-Object {
        "$($_.name) $($_.version)    $($_.license)    https://crates.io/crates/$($_.name)/$($_.version)"
    } | Set-Content -Encoding utf8 -LiteralPath "$dir/DEPENDENCIES.txt"
    Copy-Item -LiteralPath $exe.FullName,'REFERENCE-LICENSE.txt','EE2-LICENSE.txt','REVIEW.md' -Destination $dir
    Copy-Item -LiteralPath $notes -Destination "$dir/RELEASE_NOTES.md"
    # Keep full-resolution gameplay screenshots on GitHub, outside the portable ZIP.
    $guide = Get-Content -LiteralPath 'README.md' -Raw -Encoding utf8
    # The source button still targets the previous version until publication.
    $guide = $guide -replace 'releases/download/v[\w.-]+/ExileChecker-[\w.-]+-windows-x64\.zip', "releases/download/v$version/ExileChecker-$version-windows-x64.zip"
    $guide.Replace('(docs/previews/', '(https://raw.githubusercontent.com/markpernia/ExileChecker/main/docs/previews/') |
        Set-Content -LiteralPath "$dir/README.md" -Encoding utf8 -NoNewline
    New-Item -ItemType Directory -Path "$dir/icons" | Out-Null
    Copy-Item -LiteralPath 'icons/item-names.txt' -Destination "$dir/icons"
    $stem = "ExileChecker-$version"
    $names = Get-Content -LiteralPath 'icons/item-names.txt' -Encoding utf8
    $icons = @(Get-Content -LiteralPath 'icons/bundled.txt' -Encoding utf8)
    if (!$icons.Count -or ($icons | Sort-Object -Unique).Count -ne $icons.Count) {
        throw 'Empty or duplicate icon manifest'
    }
    foreach ($name in $icons) {
        if ($name -notin $names -or $name -notmatch '^[^/\\:]+\.png$') {throw "Invalid icon name: $name"}
        $icon = Get-Item -LiteralPath "icons/$name"
        if ($icon.LinkType -or $icon.PSIsContainer -or !$icon.Length -or $icon.Length -gt 512KB) {
            throw "Invalid release icon: $name"
        }
        Copy-Item -LiteralPath $icon.FullName -Destination "$dir/icons"
    }
    $zip = "$stem-windows-x64.zip"
    New-Item -ItemType Directory -Path release -Force | Out-Null
    Compress-Archive -Path "$dir/*" -DestinationPath "release/$zip" -Force
    $archive = [System.IO.Compression.ZipFile]::OpenRead("$PWD/release/$zip")
    try {
        foreach ($name in $icons) {
            if (!$archive.GetEntry("icons/$name")) {throw "Missing packaged icon: $name"}
        }
        $stream = $archive.GetEntry('ExileChecker.exe').Open()
        try {
            $archived = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash
            if ($archived -ne (Get-FileHash -LiteralPath $exe.FullName).Hash) {throw 'Packaged executable differs'}
        } finally { $stream.Dispose() }
    } finally { $archive.Dispose() }
    $hashes = foreach ($file in @("$dir/ExileChecker.exe","release/$zip")) {
        $digest = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
        "$digest  $(Split-Path -Leaf $file)"
    }
    # Keep checksums portable across Windows and Linux.
    ($hashes -join "`n") + "`n" | Set-Content -LiteralPath "release/$stem.sha256" -Encoding ascii -NoNewline
    Get-Content -LiteralPath "release/$stem.sha256"
    if ($env:GITHUB_OUTPUT) {
        "version=$version" >> $env:GITHUB_OUTPUT
        "staging=$($dir.FullName)" >> $env:GITHUB_OUTPUT
    }
} finally {
    Pop-Location
}
