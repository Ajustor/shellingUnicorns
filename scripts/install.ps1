# Install shellingUnicorns on Windows (per user, no admin rights except for
# the Microsoft Visual C++ runtime, when it is missing):
#
#   irm https://ajustor.github.io/shellingUnicorns/install.ps1 | iex
#
# Installs into %LOCALAPPDATA%\Programs\shellingUnicorns and creates a Start
# menu shortcut. The download is checked against the SHA-256 published in
# latest.json. Run it again to update.
$ErrorActionPreference = 'Stop'

$base = 'https://ajustor.github.io/shellingUnicorns'
$assetName = 'shellingUnicorns-windows-x64.exe'
$dir = Join-Path $env:LOCALAPPDATA 'Programs\shellingUnicorns'
$exe = Join-Path $dir 'shelling-unicorns.exe'

$manifest = Invoke-RestMethod "$base/latest.json"
$asset = $manifest.assets | Where-Object name -eq $assetName
if (-not $asset) { throw "Aucun binaire $assetName dans la version $($manifest.version)." }

# Rust's C runtime on Windows needs the Visual C++ runtime (VCRUNTIME140.dll),
# absent from a fresh Windows. Microsoft's installer asks for admin rights
# (UAC).
$runtime = 'HKLM:\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64'
$installed = (Get-ItemProperty $runtime -ErrorAction SilentlyContinue).Installed
if ($installed -ne 1) {
    Write-Host 'Installation du runtime Microsoft Visual C++ (requis)…'
    $redist = Join-Path ([IO.Path]::GetTempPath()) 'vc_redist.x64.exe'
    Invoke-WebRequest 'https://aka.ms/vs/17/release/vc_redist.x64.exe' -OutFile $redist -UseBasicParsing
    $process = Start-Process $redist -ArgumentList '/install', '/passive', '/norestart' -Verb RunAs -Wait -PassThru
    Remove-Item $redist -Force
    # 3010: installed, restart pending; 1638: a newer one is already there.
    if ($process.ExitCode -notin 0, 1638, 3010) {
        throw "Le runtime Visual C++ ne s'est pas installé (code $($process.ExitCode))."
    }
}

New-Item -ItemType Directory -Force -Path $dir | Out-Null
$tmp = Join-Path ([IO.Path]::GetTempPath()) $assetName
Write-Host "Téléchargement de shellingUnicorns v$($manifest.version)…"
Invoke-WebRequest $asset.url -OutFile $tmp -UseBasicParsing

$actual = (Get-FileHash $tmp -Algorithm SHA256).Hash
if ($actual -ne $asset.sha256.ToUpper()) {
    Remove-Item $tmp -Force
    throw "Empreinte SHA-256 incorrecte (attendu $($asset.sha256), obtenu $actual)."
}
Move-Item $tmp $exe -Force

$startMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\shellingUnicorns.lnk'
$shell = New-Object -ComObject WScript.Shell
$link = $shell.CreateShortcut($startMenu)
$link.TargetPath = $exe
$link.WorkingDirectory = $dir
$link.Save()

Write-Host "shellingUnicorns v$($manifest.version) installé. Lancez-le depuis le menu Démarrer."
