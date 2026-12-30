# Redraw the README's animations from the app's own sprite code. Needs ffmpeg.
#   .\tools\showcase.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$frames = Join-Path $env:TEMP "statusboard-showcase"
$out = Join-Path $root 'docs\sprites'
New-Item -ItemType Directory -Force $frames, $out | Out-Null

$env:SHOWCASE = $frames
cargo test --release --manifest-path (Join-Path $root 'Cargo.toml') showcase -- --ignored
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

# Each file is named <name>_<width>x<height>.rgb and holds 20 frames a second.
foreach ($raw in Get-ChildItem $frames -Filter *.rgb) {
    $name, $size = $raw.BaseName -split '_(?=\d+x\d+$)'
    ffmpeg -v error -y -f rawvideo -pix_fmt rgb24 -s $size -r 20 -i $raw.FullName `
        -vf "split[a][b];[a]palettegen=max_colors=128[p];[b][p]paletteuse=dither=none" -loop 0 (Join-Path $out "$name.gif")
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    Remove-Item $raw.FullName
}
Get-ChildItem $out | ForEach-Object { '{0,-16} {1,7:N0} KB' -f $_.Name, ($_.Length / 1KB) }
