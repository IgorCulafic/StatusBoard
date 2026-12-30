# Build StatusBoard, install it on C: and (re)start it on the small screen.
#   .\build.ps1          build, test, install, run
#   .\build.ps1 -NoRun   build and test only
param([switch]$NoRun)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

# Cargo needs the NUL device. If Windows is denying it, say so plainly.
cmd /c "echo x > NUL"
if ($LASTEXITCODE -ne 0) {
    Write-Host "Windows is denying access to the NUL device, so cargo cannot run. Restart the PC and run this again." -ForegroundColor Yellow
    exit 1
}

cargo test --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo build --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
if ($NoRun) { exit 0 }

# The panel runs from C:, so it starts even while the source drive is locked or unplugged.
$exe = Join-Path $PSScriptRoot 'target\release\statusboard.exe'
$dir = Join-Path $env:USERPROFILE '.statusboard'
$installed = Join-Path $dir 'statusboard.exe'
New-Item -ItemType Directory -Force $dir | Out-Null
if (Test-Path $installed) {
    Start-Process $installed -ArgumentList '--quit' -Wait
    # The old panel needs a moment to let go of its file.
    # Watched in the process list: Wait-Process can be refused access to it.
    $deadline = (Get-Date).AddSeconds(15)
    while ((Get-Process statusboard -ErrorAction SilentlyContinue) -and (Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 200
    }
    Start-Sleep -Milliseconds 300
}
Copy-Item $exe $installed -Force
# Started through Explorer so it does not close along with this terminal.
explorer.exe $installed
Write-Host "StatusBoard is running from $installed" -ForegroundColor Green
