param([Parameter(Mandatory)][string]$Exe)
$ErrorActionPreference = 'Stop'
$bytes = [IO.File]::ReadAllBytes((Get-Item -LiteralPath $Exe).FullName)
# Removing NUL bytes also catches UTF-16 paths containing ASCII separators.
$text = [Text.Encoding]::UTF8.GetString($bytes).Replace([string][char]0,'').Replace('/','\')
if ($text -match '[a-z]:\\Users\\') {throw 'Windows user path in executable'}
foreach ($dir in @($env:USERPROFILE,$env:CARGO_HOME,$env:RUSTUP_HOME,(Resolve-Path "$PSScriptRoot\..").Path)) {
    if ($dir -and $text.IndexOf($dir.Replace('/','\'),[StringComparison]::OrdinalIgnoreCase) -ge 0) {
        throw 'Local build directory in executable'
    }
}
