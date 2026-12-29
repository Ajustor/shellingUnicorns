# Changelog

Les versions suivent [Semantic Versioning](https://semver.org/lang/fr/) ; ce
fichier suit [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/).

## [Unreleased]

## [0.1.1] - 2026-12-29

### Corrigé

- `shell = "pwsh"` ou `"powershell"` introuvable sous Windows quand le PATH
  contient des guillemets (laissés par certains installateurs) ou quand
  l'app est lancée par l'Explorateur : le PATH se lit comme Windows le lit, et
  les emplacements habituels de PowerShell sont essayés.

## [0.1.0] - 2026-12-29

Première version publiée.

### Ajouté

- Terminal rapide et léger : rendu de la grille par le GPU (wgpu), couleurs
  16, 256 et 24 bits, Unicode et emoji, polices de repli du système.
- Le shell par défaut (pwsh, sinon cmd sous Windows ; `$SHELL` ailleurs),
  ou un programme donné par `-e`, dans un dossier donné par `-d`.
- Souris, sélection (mot, ligne, bloc), copier-coller, historique de
  défilement, saisie complète (IME, touches mortes, pavé numérique).
- Thème Unicorns et thèmes en TOML, police Cascadia Mono PL embarquée,
  `config.toml` relu à chaud.
- Mises à jour automatiques signées : la nouvelle version prend effet au
  prochain lancement, jamais en fermant vos shells.
- Installateur Windows (.msi) avec « Ouvrir shellingUnicorns ici » dans
  l'explorateur (option), installation en une ligne sur les trois systèmes.
