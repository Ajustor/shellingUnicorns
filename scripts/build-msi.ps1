# Build shellingUnicorns-setup.msi from a release build (repris de
# dictatingUnicorns).
#
#   cargo build --release -p app
#   pwsh scripts/build-msi.ps1 -Version 0.1.0 [-Exe target\release\shelling-unicorns.exe] [-Out shellingUnicorns-setup.msi]
#
# Needs WiX 5 and its UI extension (feature tree, licence):
#   dotnet tool install --global wix --version 5.0.2
#   wix extension add -g WixToolset.UI.wixext/5.0.2
# and Visual Studio's C++ redistributables, whose runtime DLL goes next to
# the exe. -UiExtension takes a path to WixToolset.UI.wixext.dll instead of
# the global extension.
param(
    [Parameter(Mandatory)] [string] $Version,
    [string] $Exe = 'target\release\shelling-unicorns.exe',
    [string] $Out = 'shellingUnicorns-setup.msi',
    [string] $UiExtension = 'WixToolset.UI.wixext'
)
$ErrorActionPreference = 'Stop'

# MSI versions are x.y.z only.
$Version = $Version.TrimStart('v').Split('-')[0]

# The newest Microsoft.VC14x.CRT folder of any Visual Studio edition.
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$roots = @()
if (Test-Path $vswhere) { $roots += & $vswhere -all -products * -property installationPath }
$crt = $roots |
    ForEach-Object { Get-ChildItem "$_\VC\Redist\MSVC\*\x64\Microsoft.VC14*.CRT" -Directory -ErrorAction SilentlyContinue } |
    Sort-Object { [version]($_.Parent.Parent.Name) } -Descending |
    Select-Object -First 1
if (-not $crt) { throw 'Redistribuables Visual C++ introuvables (VC\Redist\MSVC\*\x64\Microsoft.VC14*.CRT).' }
Write-Host "Runtime Visual C++ : $($crt.FullName)"

wix build -arch x64 -ext $UiExtension -culture fr-FR `
    -d "ProductVersion=$Version" -d "Exe=$Exe" -d "Crt=$($crt.FullName)" `
    -out $Out packaging\windows\main.wxs
if ($LASTEXITCODE -ne 0) { throw 'wix build a échoué' }
Write-Host "$Out prêt."
