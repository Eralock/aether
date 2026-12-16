<#
.SYNOPSIS
    Construit la release signée Ed25519 d'Aether et génère le manifeste latest.json pour GitHub Releases.
.PARAMETER KeyPath
    Chemin de la clé privée Ed25519 Tauri (par défaut : $HOME\.tauri\aether.key).
.PARAMETER ReleaseBaseUrl
    URL de base de téléchargement de la release GitHub (ex. https://github.com/<user>/aether/releases/download/v0.2.0).
    Si vide, dérivée automatiquement de tauri.conf.json.
.PARAMETER Notes
    Notes de version incluses dans latest.json.
#>
[CmdletBinding()]
param(
    [string]$KeyPath = (Join-Path $HOME ".tauri\aether.key"),
    [string]$ReleaseBaseUrl = "",
    [string]$Notes = "Mise à jour Aether"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$ProjectRoot = Split-Path -Parent $PSScriptRoot
$TauriConfPath = Join-Path $ProjectRoot "src-tauri\tauri.conf.json"

if (-not (Test-Path $KeyPath)) {
    Write-Error "Clé privée introuvable : $KeyPath. Générez-la hors du dépôt avec : npx tauri signer generate --ci -w `"$KeyPath`""
    exit 1
}

if (-not (Test-Path $TauriConfPath)) {
    Write-Error "Fichier tauri.conf.json introuvable : $TauriConfPath"
    exit 1
}

$conf = Get-Content -Raw -Encoding UTF8 $TauriConfPath | ConvertFrom-Json
$version = [string]$conf.version

if ([string]::IsNullOrWhiteSpace($ReleaseBaseUrl)) {
    $endpoint = ""
    if ($conf.plugins -and $conf.plugins.updater -and $conf.plugins.updater.endpoints.Count -gt 0) {
        $endpoint = [string]$conf.plugins.updater.endpoints[0]
    }
    if ($endpoint -match "^(https://github\.com/[^/]+/[^/]+)/releases/") {
        $ReleaseBaseUrl = "$($Matches[1])/releases/download/v$version"
    } else {
        $ReleaseBaseUrl = "https://github.com/Eralock/aether/releases/download/v$version"
    }
}

$env:TAURI_SIGNING_PRIVATE_KEY = (Get-Content -Raw -Encoding UTF8 $KeyPath).Trim()
if (-not $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) {
    $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ""
}

Write-Host "[Aether] Build Release v$version avec signature Ed25519..." -ForegroundColor Cyan
Push-Location $ProjectRoot
$prevEap = $ErrorActionPreference
$ErrorActionPreference = "Continue"
try {
    & npx tauri build
    $buildExit = $LASTEXITCODE
} finally {
    $ErrorActionPreference = $prevEap
    Pop-Location
}
if ($buildExit -ne 0) {
    throw "npx tauri build a échoué (code $buildExit)."
}

$BundleDir = Join-Path $ProjectRoot "src-tauri\target\release\bundle"
$NsisDir = Join-Path $BundleDir "nsis"
$MsiDir = Join-Path $BundleDir "msi"

$installer = Get-ChildItem -Path $NsisDir -Filter "*$version*.exe" -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -notlike "*.sig" } |
    Select-Object -First 1

if (-not $installer) {
    $installer = Get-ChildItem -Path $MsiDir -Filter "*$version*.msi" -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -notlike "*.sig" } |
        Select-Object -First 1
}

if (-not $installer) {
    Write-Error "Aucun installeur v$version trouvé dans $BundleDir"
    exit 1
}

$sigPath = "$($installer.FullName).sig"
if (-not (Test-Path $sigPath)) {
    Write-Error "Fichier de signature .sig introuvable : $sigPath"
    exit 1
}

$signature = (Get-Content -Raw -Encoding UTF8 $sigPath).Trim()
$pubDate = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
$downloadUrl = "$($ReleaseBaseUrl.TrimEnd('/'))/$($installer.Name)"

$manifest = [ordered]@{
    version   = $version
    notes     = $Notes
    pub_date  = $pubDate
    platforms = [ordered]@{
        "windows-x86_64" = [ordered]@{
            signature = $signature
            url       = $downloadUrl
        }
    }
}

$LatestJsonPath = Join-Path $BundleDir "latest.json"
$jsonText = $manifest | ConvertTo-Json -Depth 5
[System.IO.File]::WriteAllText($LatestJsonPath, $jsonText, (New-Object System.Text.UTF8Encoding($false)))

# Vérification rapide du JSON généré
$parsed = Get-Content -Raw -Encoding UTF8 $LatestJsonPath | ConvertFrom-Json
if ($parsed.version -ne $version -or [string]::IsNullOrWhiteSpace($parsed.platforms.'windows-x86_64'.signature)) {
    Write-Error "Validation de latest.json échouée."
    exit 1
}

Write-Host "[Aether] Release v$version prête :" -ForegroundColor Green
Write-Host "  Installeur : $($installer.FullName)"
Write-Host "  Signature  : $sigPath"
Write-Host "  Manifeste  : $LatestJsonPath"
Write-Host "  URL cible  : $downloadUrl"
