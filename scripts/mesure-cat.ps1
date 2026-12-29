#Requires -Version 7.0
<#
.SYNOPSIS
    Mesure le débit de shellingUnicorns sur un `type` de 100 Mo, et
    l'écart le plus long entre deux images pendant le flot.

.DESCRIPTION
    Génère une fois, dans -Dir, `gros.txt` (100 Mo de lignes ASCII de 80
    à 120 colonnes, une sur dix avec des couleurs SGR) et un config.toml
    avec `close_on_exit = "always"`. Lance ensuite le binaire release avec
    `-e cmd /c type gros.txt`, SHELLING_UNICORNS_CONFIG_DIR = -Dir (jamais
    le vrai dossier) et RUST_LOG=info, -Runs fois : mesure le temps jusqu'à
    la sortie du processus et lit la ligne `flot :` du journal. Un
    lancement qui dépasse -TimeoutSeconds est arrêté par son PID.

    Windows Terminal n'est pas lancé : la commande équivalente est
    affichée, à lancer à la main.

.EXAMPLE
    # Depuis une session pwsh, à la racine du dépôt :
    ./scripts/mesure-cat.ps1 -Dir $env:TEMP\mesure-cat
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $Dir,
    [int] $Runs = 3,
    [int] $SizeMB = 100,
    [string] $Binary = (Join-Path $PSScriptRoot '..\target\release\shelling-unicorns.exe'),
    [int] $TimeoutSeconds = 300
)

$ErrorActionPreference = 'Stop'

. (Join-Path $PSScriptRoot 'mesure-commun.ps1')
$Dir = Resolve-TestDir $Dir
if (-not (Test-Path $Binary)) {
    throw "Binaire introuvable : $Binary (cargo build --release -p app)"
}
New-Item -ItemType Directory -Force $Dir | Out-Null
$file = Join-Path $Dir 'gros.txt'
$logs = Join-Path $Dir 'journaux'
New-Item -ItemType Directory -Force $logs | Out-Null

# Le fichier, une seule fois : un bloc de 1000 lignes variées (graine
# fixe), répété jusqu'à la taille voulue.
$target = [int64]$SizeMB * 1MB
if (-not (Test-Path $file) -or (Get-Item $file).Length -ne $target) {
    $random = [Random]::new(42)
    $words = 'licorne', 'terminal', 'grille', 'atlas', 'quad', 'glyphe', 'shell', 'flot',
    'octet', 'image', 'curseur', 'couleur', 'police', 'ligne', 'colonne', 'arc-en-ciel'
    $block = [Text.StringBuilder]::new()
    for ($i = 0; $i -lt 1000; $i++) {
        $width = $random.Next(80, 121)
        $line = [Text.StringBuilder]::new()
        $colored = ($i % 10) -eq 0
        while ($line.Length -lt $width) {
            $word = $words[$random.Next($words.Count)]
            if ($colored) {
                $null = $line.Append("`e[38;5;$($random.Next(1, 231))m$word`e[0m ")
            } else {
                $null = $line.Append("$word ")
            }
        }
        # Les colonnes visibles : coupées à la largeur (les lignes colorées
        # gardent leurs séquences entières).
        $text = if ($colored) { $line.ToString() } else { $line.ToString().Substring(0, $width) }
        $null = $block.Append($text).Append("`r`n")
    }
    $bytes = [Text.Encoding]::ASCII.GetBytes($block.ToString())
    $stream = [IO.File]::Create($file)
    try {
        $written = [int64]0
        while ($written -lt $target) {
            $count = [int][math]::Min($bytes.Length, $target - $written)
            $stream.Write($bytes, 0, $count)
            $written += $count
        }
    } finally {
        $stream.Dispose()
    }
}
$size = (Get-Item $file).Length

# Fermer dès la fin de `type` : le temps du processus est celui du flot.
$config = Join-Path $Dir 'config.toml'
$wanted = 'close_on_exit = "always"'
if (Test-Path $config) {
    # Un config.toml d'un autre usage n'est jamais écrasé (la ligne
    # `updates` mise à part).
    $body = @(Get-Content -Encoding utf8 $config) -notmatch '^\s*updates\s*='
    if (($body -join "`n").Trim() -ne $wanted) {
        throw "Refusé : $config existe déjà avec un autre contenu (choisir un autre -Dir)."
    }
} else {
    Set-Content -Encoding utf8 $config $wanted
}
# Pas d'appel au site des mises à jour pendant la mesure.
Set-UpdatesOff $config

$saved = @{ RUST_LOG = $env:RUST_LOG; DIR = $env:SHELLING_UNICORNS_CONFIG_DIR }
$env:RUST_LOG = 'info'
$env:SHELLING_UNICORNS_CONFIG_DIR = $Dir
$rows = @()
try {
    for ($run = 1; $run -le $Runs; $run++) {
        $journal = Join-Path $logs ("cat-{0}.log" -f $run)
        $process = $null
        $exited = $false
        $watch = [Diagnostics.Stopwatch]::StartNew()
        try {
            $process = Start-Process -FilePath $Binary -PassThru -RedirectStandardError $journal `
                -ArgumentList '-e', 'cmd', '/c', 'type', (Format-Argument $file)
            $exited = $process.WaitForExit($TimeoutSeconds * 1000)
            $watch.Stop()
            if (-not $exited) {
                Write-Warning "run $run : pas fini en $TimeoutSeconds s, arrêté (journal : $journal)"
            }
        } finally {
            # Le processus lancé et ses descendants (cmd, conhost), s'ils
            # sont encore là (dépassement, interruption).
            if ($process) { Stop-ProcessTree $process }
        }
        $text = Get-Content -Raw -Encoding utf8 $journal -ErrorAction SilentlyContinue
        $flow = [regex]::Match([string]$text,
            'flot : [\d.]+ Mo \((?<bytes>\d+) octets\) reçus en (?<ms>\d+) ms, (?<frames>\d+) images, écart max (?<gap>[\d.]+) ms')
        $inv = [Globalization.CultureInfo]::InvariantCulture
        $seconds = $watch.Elapsed.TotalSeconds
        $received = if ($flow.Success) { [int64]$flow.Groups['bytes'].Value } else { $null }
        # ConPTY réécrit l'écran : il envoie d'ordinaire un peu plus que le
        # fichier (≈ +4 %). Moins que le fichier : la fin a pu être perdue,
        # le lancement est marqué et son débit n'est pas calculé.
        $complete = $exited -and $null -ne $received -and $received -ge $size
        if ($exited -and -not $complete) {
            Write-Warning "run $run : $received octets reçus pour $size (journal : $journal)"
        }
        $rows += [pscustomobject][ordered]@{
            run          = $run
            complet      = $complete
            total_s      = if ($exited) { [math]::Round($seconds, 2) } else { $null }
            'Mo/s'       = if ($complete) { [math]::Round($size / 1MB / $seconds, 1) } else { $null }
            recus_mo     = if ($null -ne $received) { [math]::Round($received / 1MB, 2) } else { $null }
            flot_ms      = if ($flow.Success) { [int]$flow.Groups['ms'].Value } else { $null }
            images       = if ($flow.Success) { [int]$flow.Groups['frames'].Value } else { $null }
            ecart_max_ms = if ($flow.Success) { [double]::Parse($flow.Groups['gap'].Value, $inv) } else { $null }
        }
    }
} finally {
    $env:RUST_LOG = $saved.RUST_LOG
    $env:SHELLING_UNICORNS_CONFIG_DIR = $saved.DIR
}

Write-Host ("Fichier : {0} ({1:N1} Mo). Temps total : du lancement à la sortie du processus." -f $file, ($size / 1MB))
$rows | Format-Table -Property * -AutoSize | Out-String -Width 250
Write-Host 'Windows Terminal, à lancer à la main (lire les deux heures à l''écran) :'
# `/v:on` et `!time!` : `%time%` serait développé une fois pour toute la
# ligne (les deux heures seraient celles du début).
Write-Host ("  wt cmd /v:on /c `"echo !time! & type $file & echo !time! & pause`"")
