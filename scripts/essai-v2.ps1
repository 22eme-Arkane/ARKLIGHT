# Essai de la V2 (live) : le morceau de démo et sa grille de 5 scènes, interface sur la page Live.
#   .\scripts\essai-v2.ps1                       # fenêtre de sortie, Art-Net en diffusion
#   .\scripts\essai-v2.ps1 -Output auto          # plein écran sur le 2e écran
#   .\scripts\essai-v2.ps1 -Link                 # tempo et phase suivent la session Ableton Link
# La tablette se connecte à l'adresse affichée dans Réglages (même réseau Wi-Fi) ; l'OSC
# écoute sur le port 8000. Au premier lancement, Windows demande d'autoriser le moteur sur le
# réseau privé : accepter, sinon la tablette et Link ne le voient pas.
param(
    [string]$Output = "window",
    [string]$ArtNet = "",
    [string]$Show = "",
    [switch]$Link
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
if ($Link) { $engineArgs += "--link" }
Start-Process -FilePath "$bin\arklight-live-engine.exe" -ArgumentList $engineArgs
Start-Sleep -Seconds 1
$env:ARKLIGHT_LIVE_PAGE = "live"
Start-Process -FilePath "$bin\arklight-live.exe"
