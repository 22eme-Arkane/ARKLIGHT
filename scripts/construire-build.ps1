# Construit le build de test d'ARKLIGHT LIVE : programmes en mode release, shows de démo, clip de
# test, lanceurs et notice, rangés dans dist\ARKLIGHT-LIVE-<version>\ puis compressés en .zip.
#
#   .\scripts\construire-build.ps1            # build complet
#   .\scripts\construire-build.ps1 -SansCompiler   # réutilise les programmes déjà compilés

param([switch]$SansCompiler)

$ErrorActionPreference = 'Stop'
$racine = Split-Path -Parent $PSScriptRoot
Set-Location $racine

$version = (Select-String -Path 'Cargo.toml' -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$nom = "ARKLIGHT-LIVE-$version"
$dossier = Join-Path $racine "dist\$nom"

if (-not $SansCompiler) {
    cargo build --release -p arklight-live-engine -p arklight-live-ui
    if ($LASTEXITCODE -ne 0) { throw "compilation impossible" }
}

if (Test-Path $dossier) { Remove-Item -Recurse -Force $dossier }
New-Item -ItemType Directory -Force "$dossier\shows", "$dossier\media", "$dossier\docs" | Out-Null

Copy-Item 'target\release\arklight-live.exe', 'target\release\arklight-live-engine.exe' $dossier
Copy-Item 'shows\*.json' "$dossier\shows"
Copy-Item 'media\test.mov' "$dossier\media"
Copy-Item 'LICENSE', 'NOTICE' $dossier
Copy-Item 'docs\PROTOCOLE.md', 'docs\V6_PLAN.md' "$dossier\docs"
Copy-Item 'scripts\build\LISEZ-MOI.txt' $dossier
# FFmpeg d'ArkLight (lecture des vidéos qui ne sont pas en HAP) : préparé s'il manque
if (-not (Test-Path 'tools\ffmpeg\ffmpeg.exe')) { & (Join-Path $PSScriptRoot 'preparer-ffmpeg.ps1') }
if (Test-Path 'tools\ffmpeg\ffmpeg.exe') {
    New-Item -ItemType Directory -Force "$dossier\ffmpeg" | Out-Null
    Copy-Item 'tools\ffmpeg\*' "$dossier\ffmpeg"
} else {
    Write-Warning "build sans FFmpeg : seules les vidéos HAP seront lues"
}

# lanceurs (fichiers .bat : fins de ligne Windows)
$lanceurs = @{
    '1 - ARKLIGHT LIVE.bat' = @'
@echo off
rem Interface seule : elle lance le moteur s'il ne tourne pas. Ouvrir un show avec « Ouvrir ».
cd /d "%~dp0"
start "" arklight-live.exe
'@
    '2 - Demo morceau (timeline, live, titre).bat' = @'
@echo off
rem Morceau de démo : timeline, grille live (5 scènes), titre d'ouverture, PAR en Art-Net.
cd /d "%~dp0"
taskkill /IM arklight-live-engine.exe /F >nul 2>&1
start "ARKLIGHT LIVE - moteur" arklight-live-engine.exe --show shows\demo-morceau.json --output window
timeout /t 2 /nobreak >nul
start "" arklight-live.exe
'@
    '3 - Demo lumiere et simulateur 3D.bat' = @'
@echo off
rem Lyres, matrice, tubes Astera Titan, pixel mapping par la vidéo ; ouvre la page Simulateur.
cd /d "%~dp0"
taskkill /IM arklight-live-engine.exe /F >nul 2>&1
start "ARKLIGHT LIVE - moteur" arklight-live-engine.exe --show shows\demo-lumiere.json --output window --play
timeout /t 2 /nobreak >nul
set ARKLIGHT_LIVE_PAGE=simulator
start "" arklight-live.exe
'@
    '4 - Demo mapping.bat' = @'
@echo off
rem Mapping : vidéoprojecteur à surfaces déformées et masques, mur de télés (fenêtres).
cd /d "%~dp0"
taskkill /IM arklight-live-engine.exe /F >nul 2>&1
start "ARKLIGHT LIVE - moteur" arklight-live-engine.exe --show shows\demo-mapping.json --output window --play
timeout /t 2 /nobreak >nul
set ARKLIGHT_LIVE_PAGE=mapping
start "" arklight-live.exe
'@
    'Arreter le moteur.bat' = @'
@echo off
rem Le moteur continue de jouer quand l'interface est fermée : ce fichier l'arrête.
taskkill /IM arklight-live-engine.exe /F
'@
}
foreach ($f in $lanceurs.Keys) {
    $texte = $lanceurs[$f] -replace "`r?`n", "`r`n"
    [System.IO.File]::WriteAllText((Join-Path $dossier $f), $texte + "`r`n", [System.Text.Encoding]::GetEncoding(850))
}

$zip = Join-Path $racine "dist\$nom.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path $dossier -DestinationPath $zip
$taille = [math]::Round((Get-Item $zip).Length / 1MB, 1)
Write-Output "Build prêt : $zip ($taille Mo)"
