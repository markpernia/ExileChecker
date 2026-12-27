# Convert unmodified reference screenshots to top-down BGRA for the Rust fixture test.
Add-Type -AssemblyName System.Drawing
$root = "$PSScriptRoot\..\target\fixtures"
New-Item -ItemType Directory -Force $root | Out-Null
$hashes = @{
    'overlay.jpeg'='4D5F719C224DE94561D01CC4640628327B12F305D14C3510A308907509D9BF55'
    'rune-overlay.jpeg'='C83A57E86411CDBB2FF23803058333D2EA78CE955526CE02DC1599244677244E'
    'rune-planner.png'='5C963D0CBC862D5ED86DC506132D0DB5C0EC2042DB87428FDC3AD00FCAC5CD82'
    'window.png'='22FB79D517CBB715B50FD91A5A276F63135F553010B06AB7769327BDE76E57CA'
}
foreach ($name in $hashes.Keys) {
    $path = Join-Path $root $name
    if (!(Test-Path $path)) {
        Invoke-WebRequest "https://raw.githubusercontent.com/iulicafarafrica/PathOfExpedition2/main/docs/screenshots/$name" -OutFile $path -ErrorAction Stop
    }
    if ((Get-FileHash $path).Hash -ne $hashes[$name]) {throw "Unexpected fixture $name"}
}
foreach ($path in @(
    foreach ($name in $hashes.Keys) { Join-Path $root $name }
    Get-ChildItem "$PSScriptRoot/../docs/previews/*.png" | Select-Object -ExpandProperty FullName
)) {
    $name = Split-Path $path -Leaf
    $image = [Drawing.Bitmap]::new($path)
    $rect = [Drawing.Rectangle]::new(0,0,$image.Width,$image.Height)
    $bits = $image.LockBits($rect,[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
    try {
        $pixels = [byte[]]::new($bits.Stride*$image.Height + 8)
        [BitConverter]::GetBytes($image.Width).CopyTo($pixels,0)
        [BitConverter]::GetBytes($image.Height).CopyTo($pixels,4)
        [Runtime.InteropServices.Marshal]::Copy($bits.Scan0,$pixels,8,$pixels.Length-8)
        [IO.File]::WriteAllBytes("$root/$name.bgra",$pixels)
        "$name $($image.Width) x $($image.Height)"
    } finally { $image.UnlockBits($bits); $image.Dispose() }
}
