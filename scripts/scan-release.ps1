param(
    [Parameter(Mandatory)][string]$Staging,
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+(-[a-zA-Z0-9.-]+)?$')][string]$Version
)
$ErrorActionPreference = 'Stop'
$log = 'Microsoft-Windows-Windows Defender/Operational'
$status = Get-MpComputerStatus
if (!$status.AntivirusEnabled -or !$status.RealTimeProtectionEnabled -or
    !$status.AntivirusSignatureVersion -or $status.AntivirusSignatureAge -gt 1 -or
    (Get-MpPreference).DisableArchiveScanning -ne $false) {
    throw 'Release blocked. Defender must be active with recent definitions and archive scanning.'
}
Write-Host "Defender $($status.AMEngineVersion), intelligence $($status.AntivirusSignatureVersion)"

function Get-ScanField($Event, $Name) {
    (([xml]$Event.ToXml()).Event.EventData.Data | Where-Object Name -eq $Name).'#text'
}

function Invoke-VerifiedScan([string]$Path) {
    $start = Get-Date
    Start-MpScan -ScanType CustomScan -ScanPath $Path
    # Match start and completion by ID. An unrelated scheduled scan cannot satisfy the gate.
    for ($attempt = 0; $attempt -lt 10; $attempt++) {
        Start-Sleep -Seconds 1
        $events = @(Get-WinEvent -FilterHashtable @{
            LogName=$log; StartTime=$start; Id=1000,1001,1002,1005,1116,1117,1118,1119
        } -ErrorAction SilentlyContinue)
        if ($events | Where-Object Id -ge 1116) { throw 'Defender detection or remediation during scan. Review protection history.' }
        $begin = $events | Where-Object {
            $_.Id -eq 1000 -and ((Get-ScanField $_ 'Scan Resources') -replace '^(file|folder):_?', '').TrimEnd('\') -eq $Path.TrimEnd('\')
        } | Select-Object -First 1
        if (!$begin) { continue }
        $scanId = Get-ScanField $begin 'Scan ID'
        if (!$scanId) { throw 'Missing Defender scan ID' }
        $end = $events | Where-Object {
            $_.Id -ne 1000 -and (Get-ScanField $_ 'Scan ID') -eq $scanId
        } | Select-Object -First 1
        if ($end -and $end.Id -eq 1001) {
            Write-Host "Defender scan completed $scanId for $(Split-Path -Leaf $Path)"
            return
        }
        if ($end) { break }
    }
    throw 'Could not verify Defender scan completion. Release blocked.'
}

$dir = (Resolve-Path -LiteralPath $Staging).Path
$stem = "$PSScriptRoot/../release/ExileChecker-$Version"
$zip = (Resolve-Path -LiteralPath "$stem-windows-x64.zip").Path
$exe = (Resolve-Path -LiteralPath "$dir/ExileChecker.exe").Path
$manifest = Get-Content -LiteralPath "$stem.sha256"
function Confirm-ReleaseFiles {
    foreach ($path in $exe,$zip) {
        $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
        if ($manifest -notcontains "$hash  $(Split-Path -Leaf $path)") { throw 'Release checksum mismatch' }
    }
}
Confirm-ReleaseFiles
Invoke-VerifiedScan $exe
Invoke-VerifiedScan $dir
Invoke-VerifiedScan $zip
Confirm-ReleaseFiles
