# Essai de la V1 (timeline) : le morceau de démo joué depuis la timeline, avec l'interface.
#   .\scripts\essai-v1.ps1                       # fenêtre de sortie, Art-Net en diffusion
#   .\scripts\essai-v1.ps1 -Output auto          # plein écran sur le 2e écran
#   .\scripts\essai-v1.ps1 -Show mon-show.json   # un autre show
param(
    [string]$Output = "window",
    [string]$ArtNet = "",
    [string]$Show = ""
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

cargo build --release -p arklight-live-engine -p arklight-live-ui
if ($LASTEXITCODE -ne 0) { throw "La compilation a échoué." }
$bin = Join-Path $root "target\release"

# clip de test utilisé par le morceau de démo
$clip = Join-Path $root "media\test.mov"
if (-not (Test-Path $clip)) {
    New-Item -ItemType Directory -Force (Split-Path $clip) | Out-Null
    & "$bin\arklight-live-engine.exe" --make-test-clip $clip
}
if ($Show -eq "") { $Show = Join-Path $root "shows\demo-morceau.json" }

$engineArgs = @("--show", "`"$Show`"", "--output", $Output)
if ($ArtNet -ne "") { $engineArgs += @("--artnet", $ArtNet) }
Start-Process -FilePath "$bin\arklight-live-engine.exe" -ArgumentList $engineArgs
Start-Sleep -Seconds 1
Start-Process -FilePath "$bin\arklight-live.exe"
