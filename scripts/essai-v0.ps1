# Essai de la V0 : un clip HAP et un PAR calés sur le tempo.
#   .\scripts\essai-v0.ps1                      # fenêtre de sortie, Art-Net en diffusion
#   .\scripts\essai-v0.ps1 -Output auto         # plein écran sur le 2e écran
#   .\scripts\essai-v0.ps1 -ArtNet 2.0.0.10     # vers un node Art-Net précis
#   .\scripts\essai-v0.ps1 -Endurance 3600      # test d'endurance d'1 h (bilan à la fin)
param(
    [string]$Output = "window",
    [string]$ArtNet = "255.255.255.255",
    [string]$Clip = "",
    [int]$Endurance = 0
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

cargo build --release -p arklight-live-engine -p arklight-live-ui
if ($LASTEXITCODE -ne 0) { throw "La compilation a échoué." }
$bin = Join-Path $root "target\release"

if ($Clip -eq "") {
    $Clip = Join-Path $root "media\test.mov"
    if (-not (Test-Path $Clip)) {
        New-Item -ItemType Directory -Force (Split-Path $Clip) | Out-Null
        & "$bin\arklight-live-engine.exe" --make-test-clip $Clip
    }
}

$engineArgs = @("--clip", "`"$Clip`"", "--output", $Output, "--artnet", $ArtNet)
if ($Endurance -gt 0) { $engineArgs += @("--play", "--duration", $Endurance) }
Start-Process -FilePath "$bin\arklight-live-engine.exe" -ArgumentList $engineArgs
Start-Sleep -Seconds 1
Start-Process -FilePath "$bin\arklight-live.exe"
