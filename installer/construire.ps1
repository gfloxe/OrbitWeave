# Fabrique artifacts\OrbitWeave-<version>-Setup.exe. Ne publie rien.
#   pwsh installer\construire.ps1            vrai installateur
#   pwsh installer\construire.ps1 -Essai C:\dossier   copie d'essai : autre identité, autre dossier, rien au démarrage
param([string]$Essai)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Split-Path $PSScriptRoot)
$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "([\d.]+)"').Groups[1].Value
$iscc = @("outils\InnoSetup\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup 6 n'est pas installé." }
cargo build --release --locked
New-Item -ItemType Directory -Force publish | Out-Null
Copy-Item target\release\OrbitWeave.exe, target\release\OrbitWeaveReglages.exe, LICENCES.txt publish
$options = @("/DAppVersion=$version")
if ($Essai) { $options += "/DEssai=$Essai" }
& $iscc @options installer\OrbitWeave.iss
