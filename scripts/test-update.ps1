#requires -Version 7.4
param([Parameter(Mandatory)][string]$Root)
$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path -LiteralPath $Root).Path
if ((Split-Path $Root) -ne (Resolve-Path target).Path -or
    (Split-Path $Root -Leaf) -notmatch '^update-test-[0-9a-f-]{36}$') {throw 'Expected isolated fixture root'}
if (Get-Process ExileChecker -ErrorAction SilentlyContinue) {throw 'An ExileChecker client is already running'}
if (!('UpdateWindow' -as [type])) {
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class UpdateWindow {
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent,IntPtr prev,string cls,string title);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window,out uint pid);
 [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr window,int id);
 [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr window,uint msg,IntPtr w,IntPtr l);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(IntPtr window,uint msg,IntPtr w,StringBuilder text,uint flags,uint timeout,out IntPtr result);
 public static IntPtr Find(uint pid,string cls) {
   IntPtr h=IntPtr.Zero;
   while ((h=FindWindowEx(IntPtr.Zero,h,cls,null))!=IntPtr.Zero) {
     uint owner;
     GetWindowThreadProcessId(h,out owner);
     if (owner==pid) return h;
   }
   return IntPtr.Zero;
 }
 public static string Text(IntPtr window,int id) {
   var text=new StringBuilder(512);
   IntPtr result;
   SendMessageTimeout(GetDlgItem(window,id),13,(IntPtr)512,text,2,500,out result);
   return text.ToString();
 }
 public static void Post(IntPtr window,uint msg,int value) {
   if (window==IntPtr.Zero || !PostMessageW(window,msg,(IntPtr)value,IntPtr.Zero))
     throw new Exception("Test window unavailable");
 }
}
"@
}
function Wait-UpdateCondition([string]$Label,[scriptblock]$Check) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        $value = & $Check
        if ($value -is [IntPtr]) {
            if ($value -ne [IntPtr]::Zero) {return $value}
        } elseif ($value) {return $value}
        Start-Sleep -Milliseconds 100
    } while ($timer.Elapsed.TotalSeconds -lt 45)
    throw "Timeout waiting for $Label"
}
function Get-TestClient {
    Get-Process ExileChecker -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }
}
function Invoke-UpdateScenario([string]$Scenario) {
    $folder = (New-Item -ItemType Directory -Path "$Root/$Scenario-$([guid]::NewGuid())").FullName
    $portable = "$folder/Portable App"
    $local = "$folder/Data"
    $data = "$local/ExileChecker"
    $fixture = "$data/updates/fixture"
    New-Item -ItemType Directory -Path $fixture | Out-Null
    Copy-Item -LiteralPath "$Root/original" -Destination $portable -Recurse
    $exe = (Get-Item "$portable/ExileChecker.exe").FullName
    $version = if ($Scenario -eq 'Rollback') {'9999.0.0'} else {(Get-Item $exe).VersionInfo.ProductVersion}
    Copy-Item -LiteralPath "$Root/previous.exe" -Destination $exe -Force
    Copy-Item "$Root/$version/ExileChecker-*" -Destination $fixture
    $bytes = (Get-Item "$fixture/*.zip").Length
    $state = @{manual_only=$true;channel='Preview';attempted=1;notifications=@{muted=$true}
        latest=@{preview=$version;preview_bytes=$bytes;preview_notes='Isolated test'}}
    $state | ConvertTo-Json -Depth 4 | Set-Content "$data/updates.json" -Encoding utf8NoBOM
    'diagnostics = true' | Set-Content "$data/settings.toml" -Encoding utf8NoBOM
    $settings = (Get-FileHash "$data/settings.toml").Hash
    'keep me' | Set-Content "$portable/personal.txt"
    'old guide' | Set-Content "$portable/README.md"
    $old = Start-Process -FilePath $exe -WindowStyle Hidden -WorkingDirectory $portable -PassThru -Environment @{LOCALAPPDATA=(Get-Item $local).FullName}
    try {
        $tray = Wait-UpdateCondition 'test tray' { [UpdateWindow]::Find($old.Id,'ExileChecker.Tray') }
        [UpdateWindow]::Post($tray,0x8026,0)
        $notes = Wait-UpdateCondition 'notes' { [UpdateWindow]::Find($old.Id,'ExileChecker.ReleaseNotes') }
        Wait-UpdateCondition 'download button' { [UpdateWindow]::Text($notes,104) -eq 'Download' } | Out-Null
        [UpdateWindow]::Post($notes,0x111,104)
        Wait-UpdateCondition 'verified download' {
            if ([UpdateWindow]::Text($notes,104) -eq 'Try again') {throw [UpdateWindow]::Text($notes,105)}
            [UpdateWindow]::Text($notes,104) -eq 'Install and restart'
        } | Out-Null
        $saved = "$data/updates/v$version/package.zip"
        if ((Get-FileHash $saved).Hash -ne (Get-FileHash "$fixture/*.zip").Hash) {throw 'Download mismatch'}
        foreach ($choice in 7,6) {
            if ($Scenario -eq 'Tamper' -and $choice -eq 6) {
                $bytes = [IO.File]::ReadAllBytes($saved)
                $bytes[-1] = $bytes[-1] -bxor 1
                [IO.File]::WriteAllBytes($saved,$bytes)
            }
            [UpdateWindow]::Post($notes,0x111,104)
            $prompt = Wait-UpdateCondition 'confirmation' { [UpdateWindow]::Find($old.Id,'#32770') }
            if ([UpdateWindow]::Text($prompt,65535) -notlike "*$version*") {throw 'Wrong confirmation version'}
            [UpdateWindow]::Post($prompt,0x111,$choice)
            if ($choice -eq 7) {
                Wait-UpdateCondition 'declined restart' { [UpdateWindow]::Find($old.Id,'#32770') -eq 0 } | Out-Null
                if ($old.HasExited -or (Test-Path "$portable/.ExileChecker-update")) {throw 'Decline failed'}
            }
        }
        if ($Scenario -eq 'Tamper') {
            $alert = Wait-UpdateCondition 'tamper rejection' {
                $dialog = [UpdateWindow]::Find($old.Id,'#32770')
                if ($dialog -ne 0 -and [UpdateWindow]::Text($dialog,65535) -like '*validation failed*') {$dialog}
            }
            [UpdateWindow]::Post($alert,0x111,1)
            if ($old.HasExited) {throw 'Tampered update closed the client'}
        } else {
            if (!$old.WaitForExit(10000) -or $old.ExitCode -ne 0) {throw 'Predecessor failed to shut down'}
            $client = Wait-UpdateCondition 'replacement tray and helper cleanup' {
                $candidate = Get-TestClient
                if ($candidate -and [UpdateWindow]::Find($candidate.Id,'ExileChecker.Tray') -ne 0 -and
                    !(Test-Path "$portable/.ExileChecker-update")) {$candidate}
            }
            if ($Scenario -eq 'Rollback') {
                $notice = Wait-UpdateCondition 'rollback notice' { [UpdateWindow]::Find($client.Id,'#32770') }
                if ([UpdateWindow]::Text($notice,65535) -notlike '*previous version*') {throw 'Wrong recovery notice'}
                [UpdateWindow]::Post($notice,0x111,1)
            }
        }
        $expected = if ($Scenario -eq 'Upgrade') {"$Root/original/ExileChecker.exe"} else {"$Root/previous.exe"}
        if ((Get-FileHash $exe).Hash -ne (Get-FileHash $expected).Hash) {throw 'Wrong executable'}
        if (((Get-Content "$portable/README.md" -First 1) -eq 'old guide') -eq ($Scenario -eq 'Upgrade')) {throw 'Guide mismatch'}
        if ((Get-FileHash "$data/settings.toml").Hash -ne $settings -or (Get-Content "$portable/personal.txt") -ne 'keep me') {throw 'User data changed'}
        if (Test-Path "$portable/.ExileChecker-update") {throw 'Unexpected recovery folder'}
        "$Scenario passed"
    } finally {
        foreach ($client in (Get-TestClient)) {
            $dialog = [UpdateWindow]::Find($client.Id,'#32770')
            if ($dialog -ne 0) {[UpdateWindow]::Post($dialog,0x10,0)}
            $window = [UpdateWindow]::Find($client.Id,'ExileChecker.Tray')
            if ($window -ne 0) {[UpdateWindow]::Post($window,0x10,0)}
            if (!$client.WaitForExit(5000)) {throw 'Test client did not exit'}
        }
    }
}
foreach ($scenario in 'Tamper','Upgrade','Rollback') {Invoke-UpdateScenario $scenario}
