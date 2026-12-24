# shellingUnicorns — Brief de conception

17 déc. 2026 · Alexandre Gambier

## Contexte et objectifs

shellingUnicorns est un émulateur de terminal rapide, léger et multiplateforme (Windows, macOS, Linux). Il rejoint la suite Unicorns aux côtés de Coding Unicorns, browsingUnicorns, sendingUnicorns, storingUnicorns et dictatingUnicorns, en Rust avec le kit `unicorns-ui`.

Il se construit par étapes : d'abord un terminal efficace (v0.1), puis les onglets et panneaux (v0.2), un multiplexeur d'espaces de travail (v0.3), et enfin un gestionnaire SSH (v0.4 et suivantes). Comme les autres apps de la suite, il se met à jour seul et a son site de téléchargement.

**Objectifs mesurables de la v0.1**

- Moins de 150 Mo de mémoire privée avec un onglet ouvert (hors historique de défilement). Révisé le 23/12/2026 (jalon 4e), au lieu de 50 Mo : l'app elle-même tient en ≈ 6 Mo de tas, le reste (≈ 100 Mo) est au pilote GPU (Vulkan).
- Fenêtre affichée en moins de 500 ms sur une machine récente, sans compter le chargement du shell (profil). Révisé le 23/12/2026 (jalon 4e), au lieu de « fenêtre et shell prêts en 300 ms » : ≈ 300 ms vont au pilote Vulkan (instance, chaîne d'échange).
- `cat` d'un fichier texte de 100 Mo sans figer l'interface, et au moins aussi vite que Windows Terminal sur la même machine.
- Latence de frappe (touche → caractère à l'écran) de moins d'une image à 60 Hz.
- vim, htop, less et tmux s'affichent correctement : couleurs 24 bits, souris, écran alternatif, Unicode et emoji.

**Hors périmètre, volontairement** : IA intégrée, blocs de commandes façon Warp, ligatures de police (v1), démon de sessions détachables (voir les points ouverts).

## Feuille de route par versions

| Version | Contenu |
| --- | --- |
| v0.1 Cœur | Une fenêtre, le shell par défaut détecté (pwsh, sinon cmd sous Windows ; `$SHELL` ailleurs), rendu GPU de la grille, couleurs 24 bits, Unicode et emoji, souris, sélection, copier-coller, historique de défilement, redimensionnement, thème et police Unicorns, configuration TOML. Mises à jour automatiques, site et installeurs. |
| v0.2 Onglets et panneaux | Onglets, panneaux divisés (horizontal, vertical), navigation au clavier, profils de shell (pwsh, cmd, bash, WSL, git-bash, zsh, fish), recherche dans l'historique (Ctrl+Shift+F), liens cliquables, palette de commandes (Ctrl+Shift+P). |
| v0.3 Multiplexeur | Espaces de travail par projet : disposition des onglets et panneaux, dossier et commande de démarrage de chaque panneau. Restaurés à la réouverture. Les processus ne survivent pas à la fermeture : on restaure la disposition, pas les processus. |
| v0.4 SSH | Carnet d'hôtes (import de `~/.ssh/config`), connexion dans un onglet ou un panneau, clés et agent SSH, vérification des empreintes (`known_hosts`). |
| v0.5 SSH avancé | Tunnels (transferts de ports locaux et distants), panneau SFTP en glisser-déposer. |

## Besoins fonctionnels et non fonctionnels

**Fonctionnels (v0.1)**

| ID | Besoin |
| --- | --- |
| F1 | Lancer le shell par défaut dans un PTY, dans le dossier personnel |
| F2 | Émulation VT/xterm : couleurs 16, 256 et 24 bits, gras, italique, souligné, inverse, écran alternatif, titres de fenêtre (OSC 0/2), modes souris, collage encadré (bracketed paste) |
| F3 | Saisie clavier complète : touches mortes et IME, Alt et Ctrl combinés, touches de fonction, pavé numérique, encodées en séquences VT |
| F4 | Sélection à la souris (simple, mot au double-clic, ligne au triple-clic, bloc avec Alt), copie à la sélection optionnelle, Ctrl+Shift+C / Ctrl+Shift+V (Cmd+C / Cmd+V sur macOS), clic droit pour coller (réglable) |
| F5 | Historique de défilement (10 000 lignes par défaut, réglable), molette, Maj+PgUp/PgDn |
| F6 | Redimensionnement de la fenêtre qui recalcule la grille et prévient le processus (SIGWINCH / ConPTY) |
| F7 | Police monospace embarquée, taille réglable (Ctrl+molette, Ctrl+= / Ctrl+- / Ctrl+0), repli sur les polices du système pour les caractères absents (CJK, emoji) |
| F8 | Thème Unicorns par défaut (16 couleurs ANSI à partir de la palette nuit, violet et cyan), autres thèmes chargés depuis des fichiers TOML |
| F9 | Configuration dans `config.toml` (dossier de configuration de l'OS), rechargée à chaud quand le fichier change |
| F10 | Fin du processus : message avec le code de sortie dans la fenêtre ; fermeture automatique si le code vaut 0 (réglable) |
| F11 | Mise à jour automatique (voir la section dédiée) |

**Non fonctionnels**

- Rendu limité aux lignes visibles, redessin seulement quand le PTY a produit des données ou qu'il y a une saisie, plafonné à la fréquence de l'écran.
- Aucune requête réseau, sauf la vérification des mises à jour (désactivable) et, plus tard, les connexions SSH demandées.
- Aucun `unwrap()` hors tests. L'app ne plante jamais sur une sortie de processus invalide.

## Choix techniques

**Pas d'eframe.** `unicorns-ui` ne dépend que d'`egui`. On pilote nous-mêmes winit, wgpu, egui-winit et egui-wgpu, et cela apporte quatre choses :

- **La boucle d'événements nous appartient** (`ControlFlow::Wait`) : aucune image n'est dessinée sans raison, et l'on choisit le mode de présentation (`Mailbox` si disponible, sinon `Fifo`).
- **Le rendu de la grille a un accès direct au device wgpu** : la grille est dessinée d'abord, puis egui par-dessus (barre d'onglets, palette, réglages), dans la même image.
- **Le clavier brut** : on reçoit les `KeyEvent` de winit (touche logique, touche physique, texte produit, IME), sans la perte d'informations de la couche d'egui. C'est indispensable pour les touches mortes en AZERTY et pour l'encodage VT.
- **Plusieurs fenêtres** plus faciles, par exemple pour détacher un onglet en v0.2.

Le coût est d'environ 300 à 400 lignes d'assemblage (surface, DPI, redimensionnement, commandes de fenêtre via `egui_winit::process_viewport_commands` pour la barre de titre `unicorns-ui`, presse-papiers), écrites une fois dans `presentation`.

| Fonction | Crate (version au 17/12/2026) | Remarques |
| --- | --- | --- |
| Fenêtre et événements | `winit` **0.30** | La version qu'utilise `egui-winit` 0.38. Ne pas prendre la 0.31 bêta. |
| GPU | `wgpu` **30** | La version qu'utilise `egui-wgpu` 0.38 (la 31 existe mais casserait egui-wgpu). |
| Interface | `egui` 0.38, `egui-winit` 0.38, `egui-wgpu` 0.38, `unicorns-ui` **0.6.1**, `egui-phosphor` 0.15 | Barre de titre sans cadre système, onglets, boutons, dialogues : tout vient d'`unicorns-ui`. |
| Émulation VT | `alacritty_terminal` 0.26 | Grille, analyse des séquences, historique, sélection, recherche. Moteur éprouvé (Alacritty, Zed). |
| PTY | `portable-pty` 0.9 | ConPTY sous Windows, openpty ailleurs. |
| Polices | `swash` 0.2 (rastérisation, emoji couleur), `fontdb` 0.24 (polices de repli du système), `etagere` 0.3 (atlas de glyphes) | Police embarquée : Cascadia Mono PL (OFL, variante de Cascadia Code avec les symboles Powerline, sans ligatures), remplaçable dans la configuration. |
| Presse-papiers | `arboard` 3.7 | |
| SSH (v0.4) | `russh` 0.66 | Pur Rust ; agent SSH et clés via `russh-keys`/`ssh-key`, à vérifier au jalon. |
| Configuration | `toml` 1 (analyseur seul, `preserve_order`, sans serde), `dirs-next` 2, `notify` 8 par `notify-debouncer-full` 0.7 (rechargement à chaud) | Même format que les autres apps. La surveillance porte sur le **dossier** de configuration (récursive, lots de 200 ms), pas sur le fichier : les éditeurs qui enregistrent par renommage remplacent le fichier. `SHELLING_UNICORNS_CONFIG_DIR` remplace le dossier (essais, tests de l'app). |
| Mises à jour | `ureq` 3 (feature `platform-verifier`), `sha2`, `aws-lc-rs` (Ed25519), `self-replace` 1.5, `semver` | Identique à dictatingUnicorns. |
| Erreurs et logs | `thiserror` 2 (domaine, application), `anyhow` (app), `log` + `env_logger` | |
| Tests | `rstest`, `insta`, `criterion` (banc d'essai de la grille) | |

## Rendu GPU de la grille

Le rendu est la raison d'être du choix wgpu ; il tient dans un module de `presentation` (`grid_renderer`), avec un seul pipeline et deux passes de dessin.

1. **Instantané** : sous le verrou du `Term`, on copie les seules lignes visibles dans un tampon de cellules plat `[Cell { glyph_id, fg, bg, flags }]`, puis on relâche le verrou. Aucune allocation par image : le tampon est réutilisé.
2. **Atlas de glyphes** : chaque glyphe (caractère × style × taille) est rastérisé une fois par `swash` et rangé dans une texture `etagere` (R8 pour le texte, RGBA pour les emoji couleur). Quand l'atlas est plein, on le vide et on le reconstruit.
3. **Fonds** : un quad instancié par cellule dont le fond diffère du fond par défaut (les suites de cellules de même couleur sont fusionnées).
4. **Texte** : un quad instancié par cellule non vide, qui échantillonne l'atlas. Les caractères larges (CJK, emoji) occupent deux cellules.
5. **Curseur, sélection, soulignés** : des quads supplémentaires dans la même passe.
6. egui est dessiné ensuite par `egui-wgpu`, dans la même image.

Un tampon d'instances est conservé entre deux images et réécrit seulement pour les lignes modifiées (suivi des lignes sales d'`alacritty_terminal`).

## Architecture clean

Cinq crates, comme dictatingUnicorns. Les dépendances pointent vers le domaine, jamais dans l'autre sens, et `bash scripts/check-architecture.sh` le vérifie en CI.

| Couche | Contient | Ne doit jamais contenir |
| --- | --- | --- |
| domain | `Layout` (arbre des panneaux), `Workspace`, `Profile`, `KeyBindings`, `Config` validée, `Theme`, `UpdatePolicy`, `Version` et les règles de vérification et de redémarrage, en v0.4 `SshHost` et l'analyse de `ssh_config` | I/O, threads, crates externes (hors `thiserror`) |
| application | Ports (traits), cas d'usage, erreurs applicatives | wgpu, alacritty, portable-pty, russh |
| infrastructure | Un adaptateur par port : session locale (`alacritty_terminal` + `portable-pty`), encodage clavier VT, configuration TOML, presse-papiers, mises à jour, plus tard session SSH | Règles métier, egui |
| presentation | Boucle winit, rendu wgpu de la grille, egui + `unicorns-ui` (onglets, palette, réglages), conversion des événements winit en intentions | Appels directs au PTY ou au réseau |
| app | `main.rs`, câblage, choix des adaptateurs selon l'OS | Logique métier |

**Ports principaux (application)**

| Port | Rôle |
| --- | --- |
| `TerminalSession` | `write(&[u8])`, `resize(cols, rows, cell_px)`, `snapshot_into(&mut GridBuffer)`, `scroll`, `selection`, `exit_status()` |
| `SessionFactory` | Crée une session depuis un `Profile` (local), puis depuis un `SshHost` (v0.4). Une session SSH est une `TerminalSession` comme une autre. |
| `ShellDetector` | Trouve le shell par défaut et les profils disponibles (pwsh, WSL, git-bash…) |
| `ConfigStore` (v0.1), `WorkspaceStore` (v0.3) | Lecture TOML (valeurs brutes et problèmes de lecture, clé par clé), avec surveillance du fichier |
| `Clipboard` | Lire et écrire le presse-papiers |
| `Updates` | Mises à jour : dernière version, téléchargement vérifié, installation (voir plus bas), comme dictatingUnicorns |

`GridBuffer` est un type neutre défini dans `application` : la présentation ne voit jamais les types d'`alacritty_terminal`.

**Fils d'exécution**

- Un fil par session lit le PTY, alimente le `Term` (verrou `FairMutex`), marque les lignes sales et réveille la boucle winit par un `EventLoopProxy`. Un drapeau atomique « redessin demandé » évite d'envoyer un réveil par paquet d'octets : un gros `cat` ne déclenche qu'un redessin par image.
- Le fil principal (winit) gère la saisie, la copie de l'instantané et le rendu.
- Un fil de fond fait la vérification des mises à jour et les écritures de configuration.

## Interface unicorns-ui

- Fenêtre sans cadre système. La barre de titre en dégradé d'`unicorns-ui` porte les onglets (comme browsingUnicorns), un bouton `+` et, à partir de la v0.2, la flèche de choix du profil.
- En v0.1, un seul onglet, mais la barre est déjà là.
- Version affichée en bas de la fenêtre des réglages (ouverte par Ctrl+, ou le menu de la barre de titre) : un clic vérifie les mises à jour, montre les notes de version, installe et redémarre, comme storingUnicorns.
- Réglages : une fenêtre `unicorns-ui` qui édite `config.toml` (police, taille, thème, historique, politique de mise à jour). Le fichier reste la référence et peut être édité à la main.
- Jusqu'à cette fenêtre (jalon 4c) : Ctrl+, (Cmd+, sur macOS) écrit un `config.toml` commenté s'il n'existe pas (chaque réglage avec sa valeur par défaut) et l'ouvre dans l'éditeur du système. Le dossier est celui de l'OS (`%APPDATA%\shellingUnicorns`, `~/Library/Application Support/shellingUnicorns`, `~/.config/shellingUnicorns`), ou celui de la variable d'environnement `SHELLING_UNICORNS_CONFIG_DIR` si elle est définie et non vide. Thèmes : `themes/<nom>.toml` à côté.
- Thème de l'interface clair ou sombre selon le système ; le thème du terminal est indépendant.

## Gestion des erreurs

| Situation | Comportement |
| --- | --- |
| Shell introuvable ou refus de démarrage | Le panneau affiche l'erreur, avec les boutons « Relancer » et « Changer de profil ». Pas de plantage. |
| Processus terminé | Message avec le code de sortie ; fermeture automatique si 0 (réglable) |
| `config.toml` invalide | Démarrage avec les valeurs par défaut pour les clés fautives, et un bandeau qui indique la ligne et la raison |
| Police introuvable | Repli sur la police embarquée, avec un avertissement dans le bandeau |
| Adaptateur GPU indisponible | Repli sur le backend logiciel de wgpu (`Backends::GL`, puis WARP sous Windows) ; message dans le journal |
| Mise à jour échouée | Rien n'est remplacé, l'erreur est montrée dans la carte « Mises à jour » |

Erreurs typées avec `thiserror` par crate ; `anyhow` seulement dans `app`.

## Mise à jour automatique

Même mécanisme que dictatingUnicorns (modules `domain/src/update.rs`, `application/src/use_cases/check_for_update.rs`, `infrastructure/src/update/`, `app/src/updates.rs`), à reprendre et adapter. Il n'existe pas encore de crate partagée `unicorns-updater` : on copie le code, et l'extraction en crate commune reste un chantier à part pour toute la suite.

**Déroulé**

1. Au démarrage, puis toutes les 24 h, `CheckForUpdate` lit `https://ajustor.github.io/shellingUnicorns/latest.json` sur un fil de fond.
2. La signature Ed25519 du manifeste est vérifiée avec la clé publique intégrée au binaire (`aws-lc-rs`), puis la version est comparée (`semver`).
3. Selon la politique (`Automatic`, `NotifyOnly`, `Off`), l'asset de la plateforme est téléchargé, sa taille plafonnée et son SHA-256 vérifié.
4. Le binaire est remplacé (`self-replace`), l'ancien est gardé en `.old`. **Le terminal ne redémarre jamais tout seul** : fermer l'app tuerait les shells en cours. La nouvelle version prend effet au prochain lancement ; une pastille discrète l'annonce, et « Redémarrer maintenant » demande confirmation s'il y a des processus en cours.
5. Sous Windows installé par MSI, le `.msi` est préparé et lancé avec `msiexec /quiet` à la fermeture.
6. Au lancement suivant, si l'app plante avant d'avoir affiché sa première image, elle restaure le `.old` et passe la politique à `NotifyOnly`.

**Sécurité** : manifeste signé (Ed25519, clé privée dans le secret `UPDATE_SIGNING_KEY` du dépôt, signature par `scripts/sign-manifest.py`), SHA-256 de chaque asset, HTTPS avec les certificats du système (`ureq` feature `platform-verifier`, pour les proxys d'entreprise), option `Off` pour les postes gérés.

**Tests** : `Version`, `UpdatePolicy` et `should_check` en unitaire ; cas d'usage avec `FakeUpdates` ; refus d'un manifeste mal signé ou d'un asset au SHA-256 faux.

## Site, release et installeurs

Repris de dictatingUnicorns, avec le nom changé :

| Fichier | Rôle |
| --- | --- |
| `.github/workflows/ci.yml` | fmt, clippy `-D warnings`, tests, `check-architecture.sh`, sur Windows, macOS et Ubuntu |
| `.github/workflows/release.yml` | Sur un tag `vX.Y.Z` : vérifie que le tag correspond à `Cargo.toml` et qu'une entrée existe dans `CHANGELOG.md`, construit les binaires (Windows x64, macOS arm64 et x64, Linux x64 dans un conteneur à glibc ancienne), le MSI, la release GitHub, puis `latest.json` signé et le site sur GitHub Pages |
| `.github/workflows/pages.yml` | Reconstruit le site quand `pages/`, `CHANGELOG.md` ou les scripts changent, à partir des assets de la dernière release stable |
| `pages/index.html` | Page de téléchargement au look Unicorns : détection de l'OS, bouton principal, autres plateformes, commandes d'installation, notes de version |
| `scripts/build-site.sh`, `build-pages.py`, `changelog.py`, `sign-manifest.py` | Assemblage du site, du manifeste et des notes de version |
| `scripts/install.sh`, `install.ps1` | Installation en une ligne (`curl … \| sh`, `irm … \| iex`) |
| `scripts/build-msi.ps1`, `wix/` | Installeur Windows, avec un raccourci du menu Démarrer et l'entrée « Ouvrir shellingUnicorns ici » dans le menu contextuel de l'explorateur (option) |
| `scripts/make_icon.py`, `assets/icon.png` | Icône de l'app, déclinée pour chaque OS |

Pour la première release, il faudra créer le secret `UPDATE_SIGNING_KEY` (`openssl genpkey -algorithm ed25519`), intégrer la clé publique dans le binaire et activer GitHub Pages (source : GitHub Actions).

## Arborescence du workspace Cargo

```
shellingUnicorns/
├── Cargo.toml                 # workspace, versions partagées
├── CLAUDE.md
├── CHANGELOG.md
├── crates/
│   ├── domain/                # std + thiserror
│   │   └── src/ layout.rs, workspace.rs, profile.rs, keybindings.rs,
│   │            config.rs, theme.rs, update.rs
│   ├── application/           # dépend de domain
│   │   └── src/ ports.rs, grid.rs (GridBuffer), use_cases/, fakes.rs
│   ├── infrastructure/        # dépend de application + crates externes
│   │   └── src/ session/local.rs (alacritty + portable-pty),
│   │            input/vt_encoder.rs, shells/detect.rs,
│   │            config/ (parse.rs, store.rs, template.rs,
│   │            watcher.rs), opener.rs, clipboard.rs, update/
│   ├── presentation/          # winit + wgpu + egui + unicorns-ui
│   │   └── src/ event_loop.rs, gpu.rs, grid_renderer/ (atlas.rs,
│   │            pipeline.rs, shader.wgsl), chrome.rs (barre, onglets),
│   │            settings_view.rs, input.rs
│   └── app/                   # main.rs, câblage, updates.rs
├── assets/                    # icône, police embarquée
├── docs/BRIEF.md
├── pages/index.html
├── scripts/
├── wix/
└── .github/workflows/
```

## Stratégie de tests et qualité

| Niveau | Cible | Outils | Exemples |
| --- | --- | --- | --- |
| Unitaire domaine | `Layout`, `KeyBindings`, `Config`, `Theme`, `Version`, `ssh_config` | `rstest`, `insta` | Diviser puis fermer un panneau rend la place au voisin ; un raccourci en double est signalé ; une taille de police négative est refusée |
| Unitaire application | Cas d'usage avec fakes | Fakes maison | `OpenSession` avec un `FakeSessionFactory` qui échoue : l'état du panneau devient « erreur » avec le message |
| Intégration infrastructure | PTY réel, encodage VT | `#[ignore]` pour les tests lents | Lancer `echo shelling` et retrouver le texte dans la grille ; Ctrl+C → `0x03`, Alt+b → `ESC b`, flèche haut en mode application → `ESC O A` |
| Présentation | Découpage de l'instantané en instances, atlas | `insta` | Une ligne avec fonds de couleur donne le bon nombre de quads fusionnés |
| Performance | Ingestion et rendu | `criterion` | 100 Mo de texte ingérés ; temps de préparation d'une image pleine en couleurs |
| Manuel | vim, htop, less, tmux, pwsh, WSL, AZERTY | Check-list par OS | Touches mortes `^` et `¨`, IME japonais, collage de 1 000 lignes |

**Règles** : `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` et `check-architecture.sh` verts à chaque fin de jalon ; pas de `unwrap()` hors tests ; TDD sur le domaine.

## Plan de mise en œuvre

Du cœur vers l'extérieur ; chaque jalon se termine par quelque chose de testable, et l'on s'arrête pour validation entre deux.

1. **Squelette** : workspace à cinq crates, lints, CI sur trois OS, `check-architecture.sh`, boucle winit + wgpu + egui qui ouvre une fenêtre sans cadre avec la barre de titre `unicorns-ui` (déplacer, agrandir, fermer).
   - Fini quand : la CI est verte et la fenêtre s'ouvre sur Windows, macOS et Linux.
2. **Domaine et application v0.1** : `Config`, `Theme`, `KeyBindings`, `Profile`, `UpdatePolicy` ; ports, `GridBuffer`, cas d'usage, fakes.
   - Fini quand : les tests du domaine passent, et un test en mémoire ouvre une fausse session et lit sa grille.
3. **Premier shell** : session locale (`alacritty_terminal` + `portable-pty`), détection du shell, encodage clavier VT, rendu GPU de la grille (atlas, fonds, texte, curseur), redimensionnement.
   - Fini quand : on tape des commandes dans pwsh et bash, et vim, htop et less s'affichent correctement.
4. **Confort v0.1** : sélection, copier-coller, historique de défilement, souris, IME et touches mortes, polices de repli et emoji, taille de police, configuration TOML rechargée à chaud, thèmes, fin de processus, bancs d'essai.
   - Fini quand : les objectifs mesurables de la v0.1 sont atteints et la check-list manuelle passe sur les trois OS.
5. **Publication** : mises à jour automatiques, `release.yml`, `pages.yml`, site, scripts d'installation, MSI, icône, `CHANGELOG.md`.
   - Fini quand : le tag `v0.1.0` publie le site et les binaires, et une `v0.1.1` de test s'installe toute seule sur une machine en `v0.1.0`.
6. **v0.2 Onglets et panneaux** : `Layout`, onglets, panneaux, profils, recherche, liens, palette de commandes.
7. **v0.3 Multiplexeur** : `Workspace`, `WorkspaceStore`, restauration au lancement, choix de l'espace de travail.
8. **v0.4 SSH** : carnet d'hôtes, import de `~/.ssh/config`, `russh`, clés, agent, `known_hosts`.
9. **v0.5 SSH avancé** : tunnels, panneau SFTP.

Les jalons 6 à 9 auront chacun leur mini-brief avant de commencer, pour préciser l'interface.

## Risques, spécificités OS et points ouverts

| Risque | Impact | Parade |
| --- | --- | --- |
| ConPTY sous Windows | Redimensionnement qui réécrit l'écran, quelques séquences réinterprétées | `portable-pty` en gère l'essentiel ; tests manuels avec pwsh, cmd et WSL dès le jalon 3 |
| Touches mortes et IME avec winit | Caractères perdus ou doublés en AZERTY | Utiliser `KeyEvent::text` et les événements `Ime`, testé au jalon 4 |
| Versions liées (winit 0.30, wgpu 30, egui 0.38) | Monter l'une seule casse les autres | Les monter ensemble, quand `unicorns-ui` passe à une nouvelle version d'egui |
| Pilotes GPU anciens ou machines virtuelles | Pas d'adaptateur wgpu | Repli sur le backend GL, puis WARP sous Windows |
| macOS : bundle non signé | Gatekeeper bloque l'app | Même procédure de signature que Coding Unicorns |
| Antivirus et `self-replace` | Remplacement du binaire bloqué | Binaire signé, installation MSI sous Windows |

**Points ouverts**

- Démon de sessions détachables (les processus survivent à la fermeture, comme tmux) : demande un serveur en arrière-plan et double la complexité. À rediscuter après la v0.4.
- ~~Police embarquée~~ : Cascadia Mono PL (OFL), choisie le 18/12/2026 : seule variante de Cascadia avec les symboles Powerline (vérifié sur la v2407.24).
- « Ouvrir shellingUnicorns ici » dans l'explorateur Windows : dans le MSI dès la v0.1, ou plus tard ?
- Licence : MIT, comme `unicorns-ui` et dictatingUnicorns ?
