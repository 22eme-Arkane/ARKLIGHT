# Construit l'installeur Windows d'ARKLIGHT LIVE : target\installer\ARKLIGHT-LIVE-Setup-<version>.exe
# (Inno Setup 6, comme celui d'ARKLIGHT : installer\arklight-live.iss).
#
#   .\scripts\construire-installeur.ps1                 compile puis emballe
#   .\scripts\construire-installeur.ps1 -SansCompiler   emballe les derniers programmes compilés
#
# Les programmes sont compilés à part (target\dist) avec la bibliothèque C de Windows intégrée
# (crt-static) : rien à installer en plus sur l'ordinateur de l'utilisateur. Rien n'est publié :
# l'installeur reste sur ce PC.

param([switch]$SansCompiler)

$ErrorActionPreference = 'Stop'
$racine = Split-Path -Parent $PSScriptRoot
Set-Location $racine

$version = (Select-String -Path 'Cargo.toml' -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$cible = Join-Path $racine 'target\dist'
$bin = Join-Path $cible 'release'
$sortie = Join-Path $racine 'target\installer'
$etapes = Join-Path $racine 'target\installer-stage'
$icone = Join-Path $racine '..\ARKLIGHT PC\rust\crates\arklight-desktop\assets\arklight.ico'

# ISCC.exe d'Inno Setup 6 (ARKLIGHT_ISCC=<chemin> pour un autre)
$iscc = @($env:ARKLIGHT_ISCC, 'C:\Program Files (x86)\Inno Setup 6\ISCC.exe', 'C:\Program Files\Inno Setup 6\ISCC.exe',
    (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 introuvable (ISCC.exe) : https://jrsoftware.org/isdl.php, ou ARKLIGHT_ISCC' }
if (-not (Test-Path $icone)) { throw "icône introuvable : $icone (dépôt d'ARKLIGHT dans le dossier voisin)" }

if (-not $SansCompiler) {
    $avant = $env:RUSTFLAGS
    $env:RUSTFLAGS = "$avant -C target-feature=+crt-static".Trim()
    try {
        cargo build --release --offline -p arklight-live-engine -p arklight-live-ui --target-dir $cible
        if ($LASTEXITCODE -ne 0) { throw 'compilation impossible' }
    } finally {
        $env:RUSTFLAGS = $avant
    }
}
foreach ($exe in 'arklight-live.exe', 'arklight-live-engine.exe') {
    if (-not (Test-Path (Join-Path $bin $exe))) { throw "programme absent : $bin\$exe" }
}

# pages de l'assistant : charte et conditions (RTF), images tirées du logo
$pages = python -I (Join-Path $racine 'scripts\installer_pages.py') $etapes | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'pages de l''installeur impossibles' }

# écrit dans un dossier à part puis déplacé : jamais d'installeur à moitié écrit
$tmp = Join-Path $sortie ".tmp-$PID"
New-Item -ItemType Directory -Force $tmp | Out-Null
& $iscc '/Qp' "/DAppVersion=$version" "/DBin=$bin" "/DRoot=$racine" "/DOutDir=$tmp" "/DIcon=$icone" `
    "/DLegalFr=$($pages.legal.fr)" "/DLegalEn=$($pages.legal.en)" `
    "/DWizardImages=$($pages.large -join ',')" "/DWizardSmallImages=$($pages.small -join ',')" `
    (Join-Path $racine 'installer\arklight-live.iss')
if ($LASTEXITCODE -ne 0) { throw 'Inno Setup a échoué' }
$nom = "ARKLIGHT-LIVE-Setup-$version.exe"
$final = Join-Path $sortie $nom
if (Test-Path $final) { Remove-Item -Force $final }
Move-Item (Join-Path $tmp $nom) $final
Remove-Item -Recurse -Force $tmp
$taille = [math]::Round((Get-Item $final).Length / 1MB, 1)
Write-Output "Installeur : $final ($taille Mo)"
