# Jalon 6 : v0.2 onglets et panneaux (mini-brief)

Rédigé le 30/12/2026 et validé avec l'utilisateur. Il précise la ligne v0.2 de la
feuille de route du `BRIEF.md`.

## Décisions de l'utilisateur (30/12/2026)

| Question | Décision |
| --- | --- |
| Dossier d'un nouvel onglet ou panneau | Celui du panneau actif quand le shell l'annonce par OSC 7 (`ESC ] 7 ; file://hôte/chemin BEL`), sinon le dossier personnel. `-d` et `-e` ne valent que pour le premier onglet. |
| Fermer la fenêtre avec plusieurs onglets | Une boîte unicorns-ui « Fermer N onglets ? », avec « Annuler » par défaut. Avec un seul onglet, la fenêtre se ferme sans rien demander (comme en v0.1). |
| Profils | Les shells détectés, plus des `[[profiles]]` dans `config.toml` (nom, programme, arguments, dossier). La clé `shell` existante choisit le profil par défaut. |
| Raccourcis | Ceux de Windows Terminal (Cmd à la place de Ctrl sur macOS), tous modifiables dans `[keys]` (voir plus bas). |

## Barre de titre et panneaux

```
╭──────────────────────────────────────────────────────────────────╮
│ 🦄  [ pwsh ✕ ] [ ~/dev  bash ✕ ]  +  ▾                 ─  ▢  ✕ │
├───────────────────────────────┬──────────────────────────────────┤
│ panneau 1                     │ panneau 2 (actif : liseré cyan)  │
│                               ├──────────────────────────────────┤
│                               │ panneau 3                        │
╰───────────────────────────────┴──────────────────────────────────╯
```

- **Onglets :** le `TabStrip` d'unicorns-ui 0.6.1 sur le dégradé (`on_gradient`, `shrink`, comme browsingUnicorns : `src/ui/app/chrome.rs`).
  - L'étiquette est le titre OSC 0/2 du shell, sinon le nom du profil.
  - L'infobulle donne le profil et le dossier.
  - Les onglets se réordonnent par glisser-déposer. Un clic du milieu ferme l'onglet, si `TabStrip` le permet.
  - `trailing` contient le bouton `+` et, à partir du 6c, la flèche `▾` du choix du profil.
- **Fermeture en cascade :** la fin d'un processus ferme son panneau, selon `close_on_exit`. Le dernier panneau ferme l'onglet, et le dernier onglet ferme la fenêtre.
- **Panneau actif :** un liseré de 1 px couleur accent (cyan de la palette) ; les autres panneaux n'en ont pas. Un séparateur de 1 px entre les panneaux se tire à la souris.
- **Onglets cachés :** ils continuent de lire leur PTY (le shell ne doit jamais bloquer), mais on ne prend pas d'instantané et on ne redessine pas. Seuls les panneaux de l'onglet visible sont rendus.

## Raccourcis par défaut

| Action | Raccourci | Clé `[keys]` |
| --- | --- | --- |
| Nouvel onglet (profil par défaut) | Ctrl+Shift+T | `new_tab` |
| Fermer le panneau (l'onglet s'il est seul) | Ctrl+Shift+W | `close_pane` |
| Onglet suivant / précédent | Ctrl+Tab / Ctrl+Shift+Tab (aussi sur macOS, où Cmd+Tab est pris) | `next_tab` / `previous_tab` |
| Aller à l'onglet 1 à 9 | Alt+1…9 (Cmd+1…9 sur macOS) ; pas Ctrl+Alt : sous Windows AltGr arrive comme Ctrl+Alt et volerait `# { [ \| \ @` en AZERTY | `tab_1`…`tab_9` |
| Diviser à droite / en bas (6b) | Alt+Shift+= / Alt+Shift+- | `split_right` / `split_down` |
| Changer de panneau (6b) | Alt+flèches | `focus_left`… |
| Redimensionner le panneau (6b) | Alt+Shift+flèches | `resize_left`… |
| Rechercher (6d) | Ctrl+Shift+F | `search` |
| Palette de commandes (6f) | Ctrl+Shift+P | `command_palette` |

Ces raccourcis sont pris par l'app et ne vont pas au shell. Une touche réaffectée dans `[keys]` libère l'ancienne.

## Lots

Chaque lot se termine par les quatre contrôles (fmt, clippy `-D warnings`, tests, `check-architecture.sh`), puis s'arrête pour que l'utilisateur le valide.

### 6a : plusieurs sessions et onglets

1. **Remaniement sans changement visible :** la fenêtre tient une liste d'onglets, chacun avec un panneau. L'état propre à une session sort de `Running` (`window.rs`) :
   - grille et instantané ;
   - titre, bandes d'information ;
   - fin de processus et `close_on_exit` ;
   - latence et flot ;
   - zone de l'IME, coordonnées de la souris, sélection.
2. **Onglets dans la barre de titre :**
   - nouveau, fermer, activer, réordonner ;
   - raccourcis et clés `[keys]` correspondantes ;
   - fermeture en cascade et boîte de confirmation.
3. **OSC 7 :** le dossier annoncé par le shell est retenu par session, sans que les types d'alacritty sortent d'`infrastructure`. Un nouvel onglet s'ouvre dans le dossier du panneau actif.

*Fini quand :* on ouvre, ferme, réordonne et parcourt les onglets au clavier et à la souris. Un onglet caché qui fait un `cat` ne ralentit pas l'onglet visible. Les mesures du 4e ne reculent pas : fenêtre affichée en moins de 500 ms, moins de 150 Mo privés avec un onglet, `cat` de 100 Mo au même débit.

### 6b : panneaux divisés

- `Layout` dans le domaine : un arbre binaire, avec le sens et la proportion de chaque division. Il est testé en TDD : diviser, fermer (le frère prend la place), voisin dans une direction, redimensionner avec des bornes.
- Rendu de plusieurs grilles dans une image, séparateurs, liseré du panneau actif, redimensionnement au clavier et à la souris.

*Fini quand :* on divise, navigue, redimensionne et ferme au clavier et à la souris. Chaque panneau a sa taille de PTY, et vim et htop s'y affichent bien.

### 6c : profils

- Détection :
  - Windows : pwsh, powershell, cmd, bash de Git (`Program Files\Git\bin\bash.exe`, et pas `System32\bash.exe`), et WSL avec chacune de ses distributions (`wsl.exe -l -q`, en UTF-16) ;
  - Linux et macOS : `$SHELL`, bash, zsh, fish, sh.
- `[[profiles]]` dans `config.toml`.
- La flèche `▾` dans la barre de titre ouvre un menu des profils.

*Fini quand :* chaque profil détecté sur la machine s'ouvre dans un onglet. Un profil de `config.toml` invalide est signalé avec sa ligne.

### 6d : recherche dans l'historique

- Ctrl+Shift+F ouvre une barre de recherche (unicorns-ui) en haut du panneau actif.
- Toutes les occurrences sont surlignées et l'occurrence courante est mise en valeur. Entrée et Maj+Entrée passent d'une occurrence à l'autre, Échap ferme la barre.
- Option sensible à la casse.
- Le port `TerminalSession` gagne une recherche qui rend des plages neutres.

*Fini quand :* une recherche dans 10 000 lignes répond sans saccade visible.

### 6e : liens cliquables

- Les URL `http(s)://` et `file://` sont repérées dans les lignes visibles, et les hyperliens OSC 8 sont reconnus.
- Le lien est souligné au survol avec Ctrl (Cmd), et Ctrl+clic l'ouvre avec l'`opener` existant.

*Fini quand :* une URL coupée en fin de ligne (ligne repliée) s'ouvre en entier, et OSC 8 marche avec `ls --hyperlink`.

### 6f : palette de commandes

- Ctrl+Shift+P ouvre une liste filtrée par recherche floue. Elle propose toutes les actions des raccourcis, avec leur raccourci affiché, plus « Nouvel onglet : <profil> » pour chaque profil, les réglages et la vérification des mises à jour.
- Sur le modèle de la palette de writingUnicorns.

*Fini quand :* toute action d'un raccourci est accessible depuis la palette.
