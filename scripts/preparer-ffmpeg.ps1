# Prépare le FFmpeg fourni avec ArkLight : copie un ffmpeg.exe dans tools\ffmpeg\ (hors du dépôt
# git), d'où construire-build.ps1 et l'installeur le prennent (dossier « ffmpeg » à côté du
# programme). ArkLight ne s'en sert que pour décoder : la version « essentials » suffit (la
# compression HAP est faite par ArkLight).
#
# Utilisation : .\scripts\preparer-ffmpeg.ps1 [chemin\vers\ffmpeg.exe]
# Sans chemin : le plus petit FFmpeg trouvé sur ce PC (winget, PANDORA, C:\ffmpeg, PATH).
param([string]$Source = "")

$ErrorActionPreference = 'Stop'
$racine = Split-Path -Parent $PSScriptRoot
$dest = Join-Path $racine 'tools\ffmpeg'

if ($Source -eq "") {
    $candidats = @()
    $winget = Join-Path $env:LOCALAPPDATA 'Microsoft\WinGet\Packages'
    if (Test-Path $winget) {
        $candidats += Get-ChildItem $winget -Directory -Filter '*FFmpeg*' |
            ForEach-Object { Get-ChildItem $_.FullName -Recurse -Filter 'ffmpeg.exe' -ErrorAction SilentlyContinue }
    }
    foreach ($p in @("$env:ProgramFiles\PANDORA\_internal\ffmpeg.exe", 'C:\ffmpeg\bin\ffmpeg.exe', "$env:ProgramFiles\ffmpeg\bin\ffmpeg.exe")) {
        if (Test-Path $p) { $candidats += Get-Item $p }
    }
    $surPath = Get-Command ffmpeg.exe -ErrorAction SilentlyContinue
    if ($surPath) { $candidats += Get-Item $surPath.Source }
    if ($candidats.Count -eq 0) {
        Write-Error "Aucun FFmpeg trouvé. Installez-en un (winget install Gyan.FFmpeg.Essentials) ou donnez son chemin."
    }
    $Source = ($candidats | Sort-Object Length | Select-Object -First 1).FullName
}

if (-not (Test-Path $Source)) { Write-Error "$Source introuvable" }
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item $Source (Join-Path $dest 'ffmpeg.exe') -Force
Copy-Item (Join-Path $racine 'installer\legal\FFMPEG.txt') (Join-Path $dest 'FFMPEG.txt') -Force
# licence de la version copiée, quand elle l'accompagne (paquets de gyan.dev)
$licence = Join-Path (Split-Path -Parent (Split-Path -Parent $Source)) 'LICENSE'
if (Test-Path $licence) { Copy-Item $licence (Join-Path $dest 'LICENSE.txt') -Force }

$version = (& (Join-Path $dest 'ffmpeg.exe') -hide_banner -version | Select-Object -First 1)
Write-Host "FFmpeg prêt dans $dest"
Write-Host "  source  : $Source"
Write-Host "  version : $version"
