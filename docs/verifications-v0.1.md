# Vérifications à la main de la v0.1

À cocher sur chaque système avant de déclarer la v0.1 finie (jalon 4 du
brief : « la check-list manuelle passe sur les trois OS »). Chaque point
donne la commande et le résultat attendu. Les essais se font en release
(`cargo build --release -p app`), avec un dossier de configuration
d'essai pour ne pas toucher au vrai :

```powershell
# Windows (pwsh)
$env:SHELLING_UNICORNS_CONFIG_DIR = "$env:TEMP\su-essai"
.\target\release\shelling-unicorns.exe
```

```sh
# macOS, Linux
export SHELLING_UNICORNS_CONFIG_DIR=/tmp/su-essai
./target/release/shelling-unicorns
```

**Le journal.** En release sous Windows, le binaire n'a pas de console :
rediriger sa sortie d'erreur, puis lire le fichier après la fermeture.

```powershell
$env:RUST_LOG = "info"
$p = Start-Process .\target\release\shelling-unicorns.exe -PassThru `
    -RedirectStandardError "$env:TEMP\su-essai\journal.txt"
# … essais, fermer la fenêtre …
Get-Content -Encoding utf8 "$env:TEMP\su-essai\journal.txt"
```

Sous macOS et Linux : `RUST_LOG=info ./target/release/shelling-unicorns 2> journal.txt`.

---

## Points communs (à faire sur chaque système)

### Applications plein écran

- [ ] **vim, couleurs 24 bits** : `vim` puis `:set termguicolors`,
  `:colorscheme habamax` (ou un thème 24 bits). Attendu : dégradés
  nets, pas de couleurs approchées à 256.
- [ ] **vim, souris** : `:set mouse=a`, cliquer pour placer le curseur,
  tirer pour sélectionner (mode visuel), molette pour défiler. Attendu :
  vim réagit, pas la sélection du terminal.
- [ ] **vim, écran alternatif** : quitter vim (`:q`). Attendu : l'écran
  d'avant revient, l'historique n'a pas gardé l'écran de vim.
- [ ] **vim, collage encadré** : `i` puis Ctrl+Maj+V (Cmd+V sous macOS)
  d'un bloc de code indenté de 20 lignes. Attendu : collé tel quel,
  sans indentation en cascade.
- [ ] **htop** (Linux, macOS ; sous Windows, dans WSL) : cadres et
  barres sans joints, clic sur un en-tête de colonne pour trier, molette
  dans la liste.
- [ ] **less** : `less` d'un long fichier ; Espace / b / molette pour
  défiler, `/motif` puis `n` pour chercher, `q`. Attendu : la recherche
  surligne, `q` rend l'écran d'avant.
- [ ] **tmux** (Linux, macOS) : `tmux`, Ctrl+b % puis Ctrl+b " (deux
  panneaux), `set -g mouse on` puis clic pour changer de panneau,
  tirer la séparation, molette dans un panneau. Attendu : cadres nets,
  la souris va à tmux.

### Texte

- [ ] **Unicode et emoji** : `echo 漢字 カナ 한글 👍🏽 🦄 ☺ ✓ ╔═╗║╚═╝`.
  Attendu : idéogrammes sur deux cellules, emoji en couleur (👍🏽 avec sa
  teinte, sur deux cellules), cadres jointifs.
- [ ] **Invite riche** (oh-my-posh, starship, powerlevel10k) : icônes
  Powerline et Nerd Font, arrondis, sans trou entre les segments.
- [ ] **Police du système** : `[font] family = "CaskaydiaCove Nerd Font"`
  (ou une police installée) dans config.toml. Attendu : appliquée sans
  redémarrer, après le chargement des polices (≈ 0,2 à 1,5 s au
  démarrage). Un nom inconnu : bande « police introuvable ».

### Sélection, copier-coller, historique

- [ ] **Historique** : `1..300 | % { "ligne $_" }` (pwsh) ou `seq 300`.
  Molette vers le haut, Maj+PageUp / Maj+PageDown. Attendu : l'étiquette
  « ↑ n / total » ; une frappe ramène en bas.
- [ ] **Sélection** : tirer, double-clic (mot), triple-clic (ligne),
  Alt+tirer (bloc). Copier (Ctrl+Maj+C ; Cmd+C sous macOS),
  coller dans un autre programme. Attendu : texte exact, sans blancs de
  fin de ligne.
- [ ] **Collage** : Ctrl+Maj+V, Maj+Inser, clic droit (si
  `right_click_paste = true`). Un collage multiligne dans pwsh ou bash
  n'exécute pas les lignes une à une (collage encadré).
- [ ] **Copie à la sélection** : `copy_on_select = true`, sélectionner,
  coller ailleurs sans Ctrl+Maj+C.

### Fenêtre et réglages

- [ ] **Redimensionnement** : tirer un bord et un coin, agrandir,
  restaurer. Attendu : la grille suit (`stty size` ou
  `$Host.UI.RawUI.WindowSize`), vim et htop se redessinent.
- [ ] **Taille de la police** : Ctrl+= / Ctrl+- / Ctrl+0 (Cmd sous
  macOS), Ctrl+molette. Attendu : la fenêtre garde sa taille, la grille
  change de nombre de cellules, Ctrl+0 revient à `font.size`.
- [ ] **Configuration à chaud** : Ctrl+, (Cmd+, sous macOS) ouvre
  config.toml commenté ; changer `font.size`, `font.gamma`, `theme`,
  `[window] padding`, `[cursor] style`, enregistrer. Attendu : appliqué
  sans redémarrer. Une faute de frappe (`font.size = "x"`) : bandeau avec
  la ligne ; corrigée, le bandeau part.
- [ ] **Thème personnel** : un fichier `themes/essai.toml` à côté de
  config.toml, `theme = "essai"`. Attendu : appliqué ; `printf
  '\e]11;?\a'` (bash) répond la couleur de fond du thème.

### Fin de processus

- [ ] `close_on_exit = "on_success"` (défaut) : `exit` ferme la
  fenêtre ; `exit 3` (bash) ou `exit 3` (pwsh) la garde avec la bande de
  fin, Entrée relance le shell.
- [ ] `close_on_exit = "never"` : `exit` garde la fenêtre ; Entrée
  relance.
- [ ] `close_on_exit = "always"` : `exit 3` ferme aussi.
- [ ] **Shell introuvable** : `shell = "nexistepas"`. Attendu : le premier
  shell détecté s'ouvre, une bande dit que « nexistepas » n'a pas été
  trouvé.
- [ ] **Programme introuvable** : `shelling-unicorns -e nexistepas`.
  Attendu : panneau en échec avec le message (« impossible de lancer… »),
  Entrée retente.
- [ ] **Option `-e`** : `shelling-unicorns -e vim` (ou `-e htop`) ;
  quitter le programme ferme selon `close_on_exit`. `shelling-unicorns
  -e` seul : code de sortie 2 et l'usage sur la sortie d'erreur.

### Saisie (repris du jalon 4d)

- [ ] **Touches mortes** (AZERTY) : ^e → ê, ¨i → ï, ^ Espace → ^, ^ puis
  Entrée → « ^ » puis Entrée.
- [ ] **IME** (japonais, coréen, chinois) : composition soulignée au
  curseur ; Entrée valide sans Entrée au shell ; Échap annule.
- [ ] **AltGr** (AZERTY) : AltGr+à → @ ; bépo : AltGr+Espace donne une
  espace. Russe : Ctrl+C interrompt, Alt+ф → ESC a.
- [ ] **Curseur** : `printf '\e[6 q'` (barre), `'\e[4 q'` (souligné),
  `'\e[0 q'` (retour au réglage) ; `[cursor] blink = true` : clignote au
  focus, arrêté sans focus ; contour sans focus.

### Mesures (objectifs de la v0.1)

- [ ] **Démarrage** (Windows, pwsh) : à la racine du dépôt,
  ```powershell
  ./scripts/mesure-demarrage.ps1 -ConfigDir $env:TEMP\su-mesure
  ./scripts/mesure-demarrage.ps1 -ConfigDir $env:TEMP\su-mesure -Command pwsh,-NoLogo,-NoProfile
  ./scripts/mesure-demarrage.ps1 -ConfigDir $env:TEMP\su-mesure -Command cmd
  ```
  Attendu : objectif < 300 ms pour « fenêtre montrée » (voir le bilan du
  jalon 4e dans `docs/superpowers/notes-jalons-3-4.md`). macOS, Linux :
  `RUST_LOG=info ./target/release/shelling-unicorns -e sh 2>&1 | grep
  'démarrage :'`, fermer la fenêtre, relever « fenêtre montrée » et
  « première image avec le texte du programme ».
- [ ] **Mémoire** : la colonne `ws_mo` / `prive_mo` du script de
  démarrage (Windows) ; macOS : Moniteur d'activité (« Mémoire ») ou
  `footprint $(pgrep shelling-unicorns)` ; Linux : `grep -E 'VmRSS|RssAnon'
  /proc/$(pgrep shelling-unicorns)/status`, shell ouvert, après 3 s.
  Objectif : < 50 Mo.
- [ ] **`cat` de 100 Mo** (Windows) :
  `./scripts/mesure-cat.ps1 -Dir $env:TEMP\su-cat`. Attendu : la fenêtre
  reste réactive (écart max entre images < 100 ms dans la ligne
  `flot :`), débit relevé. Puis la commande Windows Terminal affichée
  par le script, à lancer à la main, et comparer les deux temps.
  macOS, Linux : générer un fichier (`base64 /dev/urandom | head -c
  100000000 > /tmp/gros.txt`), `close_on_exit = "always"`, puis
  `time RUST_LOG=info ./target/release/shelling-unicorns -e cat
  /tmp/gros.txt 2>&1 | grep flot`, et comparer avec `time cat
  /tmp/gros.txt` dans le terminal du système (Terminal.app, GNOME
  Terminal…).
- [ ] **Latence de frappe** : lancer avec le journal, dans `cmd` puis
  dans pwsh (bash ou zsh ailleurs), taper du texte au rythme normal
  pendant 10 s, fermer la fenêtre (bouton ou Alt+F4), lire la ligne
  `latence : touche → image, N frappes, médiane …, p95 …, max …` :
  ```powershell
  $env:RUST_LOG = "info"
  $env:SHELLING_UNICORNS_CONFIG_DIR = "$env:TEMP\su-essai"
  foreach ($shell in @('cmd'), @('pwsh', '-NoLogo', '-NoProfile')) {
      $journal = "$env:TEMP\su-essai\latence-$($shell[0]).txt"
      Start-Process .\target\release\shelling-unicorns.exe -Wait `
          -ArgumentList (@('-e') + $shell) -RedirectStandardError $journal
      Select-String -Encoding utf8 'latence :|flot :' $journal
  }
  ```
  (`RUST_LOG=info,presentation=debug` donne aussi chaque frappe.)
  Objectif : médiane et p95 sous 16,7 ms (une image à 60 Hz). La mesure
  part de la réception de la touche par la fenêtre (le délai du système
  avant n'est pas compté) et finit à la présentation de l'image (le
  balayage de l'écran après n'est pas compté).

---

## Windows 11

- [ ] Tous les points communs, avec pwsh (avec et sans profil), cmd et
  WSL (`-e wsl`) ; htop, tmux et less dans WSL.
- [ ] Le shell par défaut : pwsh s'il est installé, sinon powershell,
  sinon cmd.
- [ ] Pavé numérique : Verr Num allumé, les chiffres tapent des chiffres
  dans vim (DECKPAM).
- [ ] Mise à l'échelle 125 % et 150 %, et déplacement de la fenêtre
  d'un écran à l'autre (échelles différentes) : la grille reste nette.
- [ ] Backends GPU : `$env:WGPU_BACKEND = "dx12"` puis `"gl"` ; la
  fenêtre s'ouvre et rend pareil.
- [ ] Windows Terminal, pour comparer : `cat` de 100 Mo (commande donnée
  par `scripts/mesure-cat.ps1`) et l'impression de latence.

## macOS

- [ ] Tous les points communs, avec zsh (défaut) et bash.
- [ ] `option_as_alt = "left"`, `"right"`, `"both"`, `"none"` : Option du
  côté réglé envoie Alt (ESC devant), l'autre compose (Option+e e → é).
- [ ] Cmd+C, Cmd+V, Cmd+, ; Cmd+Q ferme.
- [ ] Écran Retina et écran externe non Retina : grille nette, taille
  correcte en passant de l'un à l'autre.
- [ ] Première ouverture : la fenêtre apparaît au premier plan, déjà
  peinte (pas d'éclair).
- [ ] Bundle non signé : noter ce que dit Gatekeeper (jalon 5).

## Linux (X11 et Wayland)

- [ ] Tous les points communs, sous X11 **et** sous Wayland (GNOME et
  KDE si possible), avec bash et zsh (et fish si installé).
- [ ] Presse-papiers : copier, fermer l'app, coller ailleurs (avec et
  sans gestionnaire de presse-papiers).
- [ ] Fenêtre créée invisible puis montrée : pas d'éclair, pas de
  fenêtre qui reste invisible (Wayland : premier `present`).
- [ ] IME (fcitx5 ou ibus) sous X11 et sous Wayland.
- [ ] Mise à l'échelle fractionnaire (Wayland 125 %, 150 %).

---

## Publication (jalon 5)

À faire **après** la tâche 13 du plan du jalon 5 (clé publique commitée,
secret `UPDATE_SIGNING_KEY`, GitHub Pages) : avec la clé bouche-trou, le
binaire ne vérifie aucune mise à jour (journal : « mises à jour : pas de
clé publique dans ce binaire, aucune mise à jour possible »). Le MSI vient
du dry run de `release.yml` (artefact `shellingUnicorns-setup-msi`) ou de
la release. Pour lire le journal d'une copie installée, la lancer comme
plus haut (`RUST_LOG=info`, sortie d'erreur redirigée), avec un dossier de
configuration d'essai qui garde `updates = "automatic"`.

Noms des fichiers, **à côté de l'exécutable** (`<exe>` =
`shelling-unicorns.exe`) : `<exe>.old` (version précédente),
`<exe>.update-state` (`pending X`, `started X <secondes>`,
`rolled-back X`), `<exe>.update-lock` et `<exe>.update-trial-X` (verrous,
fichiers vides qui restent). Le `.msi` d'une mise à jour attend dans
`%TEMP%\shellingUnicorns-update…\`, la marque d'une tentative est
`%TEMP%\shellingUnicorns-update-X.tried` (10 minutes).

### Installateur Windows (MSI)

- [ ] Installation du MSI : demande UAC, licence MIT en français, arbre
  des fonctionnalités avec « « Ouvrir shellingUnicorns ici » dans
  l'explorateur » **coché**. L'app va dans
  `C:\Program Files\shellingUnicorns\` (avec `vcruntime140.dll`) ;
  raccourci « shellingUnicorns » dans le menu Démarrer.
- [ ] Clic droit sur un dossier → « Ouvrir shellingUnicorns ici » : le
  shell s'ouvre dans ce dossier. **Windows 11** : l'entrée est dans
  « Afficher d'autres options » (ou Maj+clic droit), pas dans le premier
  menu ; ce n'est pas un échec.
- [ ] Clic droit dans le **fond** d'un dossier → idem, dans le dossier
  affiché.
- [ ] Fond de **`C:\`** (la racine) : le shell est en `C:\` (l'explorateur
  passe `"C:\"`, que `-d` répare).
- [ ] Nom avec espaces et accents (`C:\Mes documents\été`) : sur le
  dossier et dans son fond.
- [ ] Icône de l'entrée du menu contextuel : la licorne.
- [ ] Réinstallation avec l'option **décochée** (Ajout/Suppression de
  programmes → Modifier, ou désinstaller puis réinstaller) : l'entrée
  disparaît. Une mise à jour `/passive` ensuite (tâche 15 du plan) la
  garde absente.
- [ ] Icône : explorateur (`shelling-unicorns.exe`), menu Démarrer, barre
  des tâches (et épinglée), barre de titre, Ajout/Suppression de
  programmes. Propriétés de l'exe → Détails : version 0.1.0, nom
  « shellingUnicorns ». Gestionnaire des tâches : « shellingUnicorns ».
- [ ] PATH : le MSI ajoute `C:\Program Files\shellingUnicorns\` à la fin
  du PATH du système. Dans un **nouveau** terminal,
  `shelling-unicorns -d .. -e cmd` ouvre cmd dans le dossier parent.
  Après désinstallation, l'entrée a disparu du PATH.
- [ ] Version sans console : `(Get-Item "C:\Program Files\shellingUnicorns\shelling-unicorns.exe").VersionInfo.ProductVersion`
  → `0.1.0` (`--version` n'écrit rien dans une console en release sous
  Windows).
- [ ] Deux MSI de même version (celui du dry run puis celui de la
  release, tous deux 0.1.0) : le second **remplace** le premier ; une
  seule entrée dans Ajout/Suppression de programmes.
- [ ] `install.ps1` (`irm https://ajustor.github.io/shellingUnicorns/install.ps1 | iex`) :
  copie dans `%LOCALAPPDATA%\Programs\shellingUnicorns\shelling-unicorns.exe`,
  raccourci du menu Démarrer, runtime Visual C++ installé s'il manque,
  dossier ajouté **une fois** au PATH de l'utilisateur (relancer le
  script ne le double pas ; les `%VARIABLES%` du PATH restent telles
  quelles). Les accents des messages s'affichent bien (Windows
  PowerShell 5.1 et pwsh 7).
- [ ] `install.ps1` **pendant que shellingUnicorns tourne** (copie
  portable ouverte) : le script réussit ; la fenêtre ouverte continue ;
  le prochain lancement est la nouvelle version ; un
  `shelling-unicorns.exe.replaced-…` reste à côté tant que la fenêtre
  est ouverte, et disparaît au passage suivant du script.

### Mises à jour (tâche 15 du plan, étape 6)

Préparer une v0.1.0 installée des deux façons (MSI et `install.ps1`),
puis publier une v0.1.1. Le premier contrôle a lieu 20 s après le
lancement ; compter une trentaine de secondes avec le téléchargement.

- [ ] **Copie portable, vraie mise à jour** : la pastille dit « v0.1.1
  prête » ; `<exe>.old` est là ; `<exe>.update-state` contient
  `pending 0.1.1`. **Rien ne redémarre** : les shells continuent.
  Clic sur la pastille → le dialogue demande confirmation ; « Annuler »
  ne fait rien ; « Redémarrer » relance en 0.1.1
  (`(Get-Item $exe).VersionInfo.ProductVersion`, ou l'info-bulle : en
  release, `--version` n'écrit rien dans une console sous Windows), avec les mêmes `-e` / `-d`. Après la première image,
  `.update-state` et `.old` disparaissent (journal : « la version 0.1.1
  a démarré, essai réussi »).
- [ ] **Copie portable, vrai retour en arrière** (tâche 15, étape 6 g) :
  en 0.1.1, copier la v0.1.0 en `<exe>.old`, écrire `started 0.1.1 1`
  dans `<exe>.update-state`, lancer avec `RUST_LOG=info`. Attendu : « la
  version 0.1.1 a planté avant sa première image : retour à la
  précédente », la v0.1.0 se relance, `.update-state` contient
  `rolled-back 0.1.1`, la pastille dit « v0.1.1 disponible » (annoncée,
  **pas** réinstallée). Remettre la 0.1.1 avec `install.ps1` :
  `.update-state` disparaît au lancement suivant.
- [ ] **Échange raté** (copie portable en 0.1.0, avant que la v0.1.1 ne
  soit trouvée) : tenir l'exe ouvert sans partage d'effacement, ce qui
  empêche de le renommer :

  ```powershell
  $exe = "$env:LOCALAPPDATA\Programs\shellingUnicorns\shelling-unicorns.exe"
  $h = [IO.File]::Open($exe, 'Open', 'Read', 'Read')
  # lancer l'app (RUST_LOG=info, sortie d'erreur redirigée), attendre 40 s
  $h.Dispose()
  ```

  Attendu : un journal « mises à jour : … » (installation refusée), pas
  de pastille, **l'exe est toujours là et se lance en 0.1.0**, pas de
  `.old` ni de `.update-state`, pas de fichier
  `shellingUnicorns-update*` oublié dans le dossier. Variante : exe en
  lecture seule (`attrib +R $exe`, puis `attrib -R $exe`) ; noter si
  l'échange échoue ou passe : dans les deux cas il doit rester un exe qui
  se lance.
- [ ] **MSI par le script de mise à jour** : la pastille dit « v0.1.1
  prête », info-bulle « … s'installera à la fermeture ». Fermer la
  fenêtre : `msiexec` affiche la demande UAC puis une barre de
  progression, **l'app ne se rouvre pas**, le lancement suivant est en
  0.1.1, le choix du menu contextuel est gardé. **À confirmer** : le
  script garde le `.msi` ouvert en lecture seule (partage `Read`) pendant
  `msiexec` ; vérifier que `msiexec` l'ouvre bien malgré ce handle. S'il
  échoue, noter son code de sortie (Observateur d'événements → Journaux
  Windows → Application, source MsiInstaller) et le message.
- [ ] **MSI par « Redémarrer maintenant »** (avec une v0.1.2, ou en
  refaisant l'essai) : l'app se ferme, l'installation se fait, **l'app se
  rouvre** après.
- [ ] **Plusieurs fenêtres** : deux fenêtres de la copie portable ouvertes
  à quelques secondes d'écart avant la publication de la v0.1.1. Un seul
  `.old` ; le journal de l'autre dit que la version est déjà installée
  (« mises à jour : 0.1.1 non installée (état : …) ») ; les deux montrent
  « v0.1.1 prête ». Côté MSI, deux fenêtres ouvertes : fermer la
  première ne lance **pas** `msiexec` ; il attend la dernière ; **une
  seule** demande UAC ; aucune fenêtre ni aucun shell n'est fermé par
  l'installeur.
- [ ] **UAC refusé** : à la demande UAC du MSI, répondre « Non ». Après
  une simple fermeture : rien ne se rouvre, l'app reste en 0.1.0. Après
  « Redémarrer maintenant » : l'app **se rouvre** quand même (en 0.1.0).
  Une nouvelle demande UAC ne vient pas avant 10 minutes (marque
  `.tried`).
- [ ] **Fenêtre élevée ouverte** pendant l'installation du MSI : une
  fenêtre lancée « en tant qu'administrateur » reste ouverte, fermer les
  autres. Attendu : `msiexec` **ne se lance pas** tant qu'elle est
  ouverte (le script ne lit pas son chemin et l'attend), puis s'installe
  quand on la ferme.
- [ ] **`updates = "off"`** : aucun contrôle dans le journal, aucune
  connexion (Resource Monitor ou pare-feu).

### macOS et Linux

- [ ] `curl -fsSL https://ajustor.github.io/shellingUnicorns/install.sh | sh` :
  binaire dans `~/.local/bin/shelling-unicorns` (ou
  `SHELLINGUNICORNS_INSTALL_DIR`), empreinte vérifiée. Relancé pendant
  que l'app tourne : il réussit, l'app ouverte continue.
- [ ] Linux : entrée « shellingUnicorns » dans le menu des applications
  (`.desktop`, catégorie Terminal), avec l'icône.
- [ ] Icône de la fenêtre sous X11 (barre des tâches, Alt+Tab). Sous
  Wayland, l'icône vient du `.desktop` (pas de la fenêtre).
- [ ] Identité de la fenêtre : `xprop WM_CLASS` (X11) donne
  `"shellingUnicorns", "shellingUnicorns"` ; sous Wayland (GNOME, KDE) la
  fenêtre est rattachée à l'entrée « shellingUnicorns » du dock, pas à
  une icône générique (`app_id`, `StartupWMClass` du `.desktop`).
- [ ] macOS : noter ce que dit Gatekeeper ; la commande `xattr` donnée
  par le script débloque le binaire.
- [ ] Mise à jour de la copie (comme la copie portable Windows) : `.old`,
  `.update-state`, relance par « Redémarrer maintenant ».
- [ ] **Avant le tag** (tâche 13) : Settings → Environments →
  `github-pages` a la règle de tag `v*` (sinon le job `pages` échoue sur
  le tag ; reprise : ajouter la règle puis « Re-run failed jobs », ou
  lancer `pages.yml` à la main).
