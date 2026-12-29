#Requires -Version 7.0
<#
.SYNOPSIS
    Mesure le démarrage de shellingUnicorns (jalons « démarrage : » du
    journal) et sa mémoire, sur N lancements.

.DESCRIPTION
    Lance le binaire release N fois avec RUST_LOG=info et
    SHELLING_UNICORNS_CONFIG_DIR = -ConfigDir (obligatoire : jamais le vrai
    dossier de configuration). Attend « première image avec le texte du
    programme » dans la sortie d'erreur (30 s au plus), lit la mémoire
    (working set et privée) 3 s après, puis arrête le processus lancé (par
    son PID, et ses enfants restés en vie). Affiche une ligne par
    lancement, une colonne par jalon (ms depuis le début du processus),
    puis la médiane.

.EXAMPLE
    # Depuis une session pwsh, à la racine du dépôt :
    ./scripts/mesure-demarrage.ps1 -ConfigDir $env:TEMP\mesure
    ./scripts/mesure-demarrage.ps1 -ConfigDir $env:TEMP\mesure -Command pwsh,-NoLogo,-NoProfile
    ./scripts/mesure-demarrage.ps1 -ConfigDir $env:TEMP\mesure -Command cmd -Runs 10
    # Depuis un autre shell (`pwsh -File` passe « a,b » en un seul
    # argument : le script le recoupe aux virgules) :
    pwsh -NoProfile -File scripts/mesure-demarrage.ps1 -ConfigDir C:\temp\mesure -Command pwsh,-NoLogo,-NoProfile
#>
[CmdletBinding()]
param(
    # Le dossier de configuration des essais (créé s'il manque).
    [Parameter(Mandatory)] [string] $ConfigDir,
    [int] $Runs = 5,
    # Le programme et ses arguments, passés à `-e` (rien : le shell de la
    # configuration).
    [string[]] $Command = @(),
    [string] $Binary = (Join-Path $PSScriptRoot '..\target\release\shelling-unicorns.exe'),
    [int] $TimeoutSeconds = 30,
    # Le délai entre le texte affiché et la lecture de la mémoire.
    [int] $MemoryDelaySeconds = 3,
    # Le filtre du journal (`info,presentation=debug` : le détail des
    # étapes, journaux dans <ConfigDir>\journaux).
    [string] $Log = 'info'
)

$ErrorActionPreference = 'Stop'

# `pwsh -File … -Command a,b` arrive en une seule chaîne « a,b ».
if ($Command.Count -eq 1 -and $Command[0].Contains(',')) {
    $Command = $Command[0].Split(',')
}

. (Join-Path $PSScriptRoot 'mesure-commun.ps1')
$ConfigDir = Resolve-TestDir $ConfigDir
if (-not (Test-Path $Binary)) {
    throw "Binaire introuvable : $Binary (cargo build --release -p app)"
}
New-Item -ItemType Directory -Force $ConfigDir | Out-Null
# Le démarrage mesuré ne compte aucun appel au site des mises à jour.
Set-UpdatesOff (Join-Path $ConfigDir 'config.toml')
$logs = Join-Path $ConfigDir 'journaux'
New-Item -ItemType Directory -Force $logs | Out-Null

# Les jalons, dans l'ordre des colonnes (libellés du journal → colonnes).
$milestones = [ordered]@{
    'configuration lue'                         = 'config'
    'adaptateur GPU prêt'                       = 'gpu'
    'première image présentée'                  = 'image1'
    'fenêtre montrée'                           = 'fenetre'
    'processus lancé'                           = 'processus'
    'premiers octets du programme'              = 'octets'
    'première image avec le texte du programme' = 'texte'
    'polices du système chargées'               = 'polices'
}
$pattern = 'INFO\s+\S+\]\s+démarrage : (?<label>.+?)(?: \((?<detail>.*)\))? à (?<ms>[\d.]+) ms'

$arguments = @()
if ($Command.Count -gt 0) {
    $arguments = @('-e') + ($Command | ForEach-Object { Format-Argument $_ })
}

$saved = @{ RUST_LOG = $env:RUST_LOG; DIR = $env:SHELLING_UNICORNS_CONFIG_DIR }
$env:RUST_LOG = $Log
$env:SHELLING_UNICORNS_CONFIG_DIR = $ConfigDir
$rows = @()
$gpu = $null
try {
    for ($run = 1; $run -le $Runs; $run++) {
        $journal = Join-Path $logs ("demarrage-{0}.log" -f $run)
        $start = @{
            FilePath              = $Binary
            RedirectStandardError = $journal
            PassThru              = $true
        }
        if ($arguments.Count -gt 0) { $start.ArgumentList = $arguments }
        $row = [ordered]@{ run = $run }
        $memory = $null
        $shown = $false
        $process = $null
        try {
            $process = Start-Process @start
            $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
            while ((Get-Date) -lt $deadline -and -not $process.HasExited) {
                Start-Sleep -Milliseconds 100
                $text = Get-Content -Raw -Encoding utf8 $journal -ErrorAction SilentlyContinue
                if ($text -and $text.Contains('démarrage : première image avec le texte du programme')) {
                    $shown = $true
                    break
                }
                # Le programme n'a pas pu être lancé : inutile d'attendre.
                if ($text -and $text.Contains('ouverture de la session :')) { break }
            }
            if ($shown) {
                Start-Sleep -Seconds $MemoryDelaySeconds
                $memory = Get-Process -Id $process.Id -ErrorAction SilentlyContinue
                Write-Verbose ("run {0} : WS {1} privée {2}" -f $run, $memory.WorkingSet64, $memory.PrivateMemorySize64)
            }
        } finally {
            # Toujours, même interrompu (Ctrl+C) : le processus lancé et ses
            # descendants.
            if ($process) { Stop-ProcessTree $process }
        }

        $text = Get-Content -Raw -Encoding utf8 $journal -ErrorAction SilentlyContinue
        foreach ($column in $milestones.Values) { $row[$column] = $null }
        foreach ($match in [regex]::Matches([string]$text, $pattern)) {
            $label = $match.Groups['label'].Value
            if ($milestones.Contains($label)) {
                $row[$milestones[$label]] = [double]::Parse(
                    $match.Groups['ms'].Value, [Globalization.CultureInfo]::InvariantCulture)
                if ($label -eq 'adaptateur GPU prêt') { $gpu = $match.Groups['detail'].Value }
            }
        }
        $row['ws_mo'] = if ($memory) { [math]::Round($memory.WorkingSet64 / 1MB, 1) } else { $null }
        $row['prive_mo'] = if ($memory) { [math]::Round($memory.PrivateMemorySize64 / 1MB, 1) } else { $null }
        if (-not $shown) { Write-Warning "run $run : pas de texte en $TimeoutSeconds s (journal : $journal)" }
        $rows += [pscustomobject]$row
    }
} finally {
    $env:RUST_LOG = $saved.RUST_LOG
    $env:SHELLING_UNICORNS_CONFIG_DIR = $saved.DIR
}

function Get-Median([double[]] $values) {
    if ($values.Count -eq 0) { return $null }
    $sorted = $values | Sort-Object
    $mid = [math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2) { $sorted[$mid] } else { ($sorted[$mid - 1] + $sorted[$mid]) / 2 }
}

$median = [ordered]@{ run = 'médiane' }
foreach ($column in @($milestones.Values) + @('ws_mo', 'prive_mo')) {
    $values = @($rows | ForEach-Object { $_.$column } | Where-Object { $null -ne $_ })
    $median[$column] = Get-Median $values
}
$rows += [pscustomobject]$median

$what = if ($Command.Count -gt 0) { "-e $($Command -join ' ')" } else { 'shell de la configuration' }
Write-Host "Démarrage ($what), $Runs lancement(s), ms depuis le début du processus ; GPU : $gpu"
$rows | Format-Table -Property * -AutoSize | Out-String -Width 250
