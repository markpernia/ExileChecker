param([ValidateRange(1,10)][int]$Samples = 3)
$ErrorActionPreference = 'Stop'
Push-Location "$PSScriptRoot\.."
try {
    $build = cargo test --release --no-run --locked --message-format json | ConvertFrom-Json
    if ($LASTEXITCODE) {throw 'Release tests failed to build'}
    $test = ($build | Where-Object { $_.executable -and $_.profile.test -and $_.target.name -eq 'ExileChecker' }).executable
    if (!$test) {throw 'Release test runner missing'}
    for ($i=1; $i -le $Samples; $i++) {
        $out = "$PWD\target\bench-$i.log"
        $err = "$PWD\target\bench-error-$i.log"
        $proc = Start-Process -FilePath $test -WorkingDirectory "$PWD\crates\app" -ArgumentList 'desktop_integration --ignored --nocapture' -WindowStyle Hidden -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
        $peak = 0L
        while (!$proc.WaitForExit(5)) {
            $proc.Refresh()
            $peak = [Math]::Max($peak,$proc.PeakWorkingSet64)
        }
        Get-Content -LiteralPath $out,$err
        "Peak working set $peak bytes"
        if ($proc.ExitCode) {throw 'Desktop test failed'}
    }
} finally {
    Pop-Location
}
