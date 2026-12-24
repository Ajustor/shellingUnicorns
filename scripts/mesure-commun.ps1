#Requires -Version 7.0
# Fonctions communes aux scripts de mesure (chargées par `. $PSScriptRoot\mesure-commun.ps1`).

# Le chemin complet de `Dir`, refusé s'il est dans le vrai dossier de
# configuration de l'app (ou s'il l'est) : les mesures n'y écrivent jamais.
function Resolve-TestDir([string] $Dir) {
    $full = [IO.Path]::GetFullPath($Dir).TrimEnd('\')
    $real = [IO.Path]::GetFullPath((Join-Path $env:APPDATA 'shellingUnicorns')).TrimEnd('\')
    if ($full -ieq $real -or $full.StartsWith("$real\", [StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusé : $full est dans le vrai dossier de configuration ($real)."
    }
    $full
}

# Les mesures ne contactent jamais le site des mises à jour : `config` (un
# config.toml des essais) porte `updates = "off"`. Créé s'il manque ; la
# ligne est mise en tête (hors de toute table) si la clé n'y est pas ;
# refusé si la clé y a une autre valeur.
function Set-UpdatesOff([string] $Config) {
    $line = 'updates = "off"'
    if (-not (Test-Path $Config)) {
        Set-Content -Encoding utf8 $Config $line
        return
    }
    $text = Get-Content -Raw -Encoding utf8 $Config
    if ($null -eq $text) { $text = '' }
    $current = [regex]::Match($text, '(?m)^\s*updates\s*=.*$')
    if (-not $current.Success) {
        Set-Content -Path $Config -Value ("$line`n" + $text) -NoNewline -Encoding utf8
    } elseif ($current.Value.Trim() -notmatch '^updates\s*=\s*"off"$') {
        throw "Refusé : $Config règle déjà « $($current.Value.Trim()) » (les mesures veulent $line)."
    }
}

# Un argument pour une ligne de commande Windows (règles de
# CommandLineToArgvW) : vide → "", guillemets échappés, barres obliques
# inverses doublées devant un guillemet et en fin d'argument entre
# guillemets.
function Format-Argument([string] $Arg) {
    if ($Arg.Length -gt 0 -and $Arg -notmatch '[\s"]') { return $Arg }
    $out = [Text.StringBuilder]::new('"')
    $backslashes = 0
    foreach ($ch in $Arg.ToCharArray()) {
        if ($ch -eq '\') {
            $backslashes++
            continue
        }
        if ($ch -eq '"') {
            $null = $out.Append('\', 2 * $backslashes + 1).Append('"')
        } else {
            $null = $out.Append('\', $backslashes).Append($ch)
        }
        $backslashes = 0
    }
    $null = $out.Append('\', 2 * $backslashes).Append('"')
    $out.ToString()
}

# Arrête `Process` et tous ses descendants (shell, conhost, leurs enfants),
# sans erreur si certains sont déjà partis. Seulement les processus créés
# après leur parent : un PID réutilisé garde son ancien ParentProcessId.
function Stop-ProcessTree([Diagnostics.Process] $Process) {
    $all = @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue)
    $tree = [Collections.Generic.List[object]]::new()
    $queue = [Collections.Generic.Queue[object]]::new()
    $queue.Enqueue(@{ Id = $Process.Id; Created = $Process.StartTime })
    while ($queue.Count -gt 0) {
        $parent = $queue.Dequeue()
        foreach ($child in $all | Where-Object {
                $_.ParentProcessId -eq $parent.Id -and $_.CreationDate -ge $parent.Created }) {
            $entry = @{ Id = [int]$child.ProcessId; Created = $child.CreationDate }
            $tree.Add($entry)
            $queue.Enqueue($entry)
        }
    }
    Stop-Process -Id $Process.Id -Confirm:$false -ErrorAction SilentlyContinue
    $null = $Process.WaitForExit(5000)
    foreach ($entry in $tree) {
        Stop-Process -Id $entry.Id -Confirm:$false -ErrorAction SilentlyContinue
    }
}
