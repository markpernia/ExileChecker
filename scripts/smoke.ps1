param([string]$Exe = "$PSScriptRoot\..\target\release\ExileChecker.exe", [ValidateRange(1,120)][int]$Seconds=5)
$ErrorActionPreference = 'Stop'
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class TrayCheck {
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string cls,string title);
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h,out uint id);
 [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h,uint msg,IntPtr w,IntPtr l);
}
"@
function Get-TrayOwner([IntPtr]$Window) {
    [uint32]$owner = 0
    [void][TrayCheck]::GetWindowThreadProcessId($Window,[ref]$owner)
    return $owner
}
if ([TrayCheck]::FindWindow('ExileChecker.Tray','ExileChecker') -ne 0) { throw 'Close ExileChecker before testing' }
$app = Start-Process -FilePath $Exe -WindowStyle Hidden -PassThru
try {
    if (!$app.WaitForInputIdle(5000)) {throw 'App did not become idle'}
    $window = [TrayCheck]::FindWindow('ExileChecker.Tray','ExileChecker')
    if ((Get-TrayOwner $window) -ne $app.Id) {throw 'Tray window missing'}
    & "$PSScriptRoot\check-menu.ps1" -ProcessId $app.Id
    $duplicate = Start-Process -FilePath $Exe -WindowStyle Hidden -PassThru
    if (!$duplicate.WaitForExit(3000) -or $duplicate.ExitCode -ne 0) {throw 'Duplicate did not exit cleanly'}
    Start-Sleep -Milliseconds 750
    $app.Refresh()
    $start = $app.TotalProcessorTime
    Start-Sleep -Seconds $Seconds
    $app.Refresh()
    if ($app.HasExited) {throw 'Unexpected shutdown'}
    "$($Seconds)s idle CPU time: $(($app.TotalProcessorTime-$start).TotalMilliseconds) ms. Working set: $($app.WorkingSet64) bytes."
} finally {
    if ($window -and (Get-TrayOwner $window) -eq $app.Id) {
        [void][TrayCheck]::PostMessageW($window,16,0,0)
    }
}
if (!$app.WaitForExit(3000) -or $app.ExitCode -ne 0) {throw 'Shutdown failed'}
'Tray startup, duplicate launch and graceful shutdown passed.'

