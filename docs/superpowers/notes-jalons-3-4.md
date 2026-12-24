# Notes pour les jalons 3 et 4

Relevées pendant la relecture du jalon 2. À relire avant de planifier les
jalons 3 (infrastructure : PTY, alacritty_terminal) et 4 (configuration,
présentation).

## Sessions et `Notify` (jalon 3)

- `Notify` est appelé après chaque changement visible (sortie, fin du
  processus, titre), jamais sous le verrou interne de la session. Les
  appels rapprochés se regroupent avec un drapeau atomique « déjà prévenu »,
  remis à zéro par la présentation quand elle redessine.
- `title()` et `exit_status()` ne se lisent qu'après un notify.
- `snapshot_into` : copie brute sous le verrou, rien d'autre. Les couleurs
  se résolvent dans la présentation avec le thème. Les couleurs
  `Dim*`/`Bright*` d'alacritty deviennent `Indexed` (+ `DIM` pour les
  `Dim*`).
- `write` ne bloque jamais : un fil d'écriture reçoit les octets par canal.
- Les réponses du terminal (DSR, DA : `Event::PtyWrite` d'alacritty)
  passent par ce même écrivain, qui doit donc être partagé.
- ConPTY ne signale pas de fin de fichier quand l'enfant se termine : un fil
  `child.wait()` relève le code de sortie et notifie.
- Fermer un panneau tue l'enfant sans attendre la fin du fil de lecture
  (pas de `join` bloquant) ; envisager un `close()` explicite sur la
  session.
- `SessionError::Io` : un `BrokenPipe` ou une fin de fichier sur le PTY
  deviennent `SessionError::Exited`.
- `SessionFactory::open` est synchrone : mesurer le temps de lancement sous
  ConPTY avant de décider d'un lancement en arrière-plan.
- `OpenSession` appelle `detector.profiles()` à chaque ouverture : l'adaptateur
  garde le résultat en cache (l'énumération WSL est lente).
- Un accesseur des modes du terminal (souris, collage encadré, focus)
  viendra plus tard, avec l'encodage des touches.

## Grille

- Couverture SGR incomplète : les styles de soulignement (double, ondulé,
  pointillé…) tiennent dans les bits libres de `CellFlags` ; la couleur de
  soulignement (SGR 58) et les liens OSC 8 manquent.
- Garder `Cell: Copy` : les graphèmes (marques combinantes, ZWJ) iront dans
  une table à part, la cellule n'en portant qu'un indice.

## Configuration (jalon 4)

- Lecture avec `toml` et la feature `preserve_order` : l'ordre des actions
  de `[keys]` compte (le premier gagne un conflit).
- `keys.<action>` accepte une chaîne ou un tableau de chaînes ; les deux
  donnent un `Vec<String>`.
- Les clés inconnues ou mal écrites et les valeurs du mauvais type
  deviennent des `ConfigIssue` (dans `ReadConfig.issues`).
- Relier chaque clé à sa ligne du TOML pour que le bandeau donne « la ligne
  et la raison ».
- Les thèmes en fichiers sont passés à `LoadConfig.themes` (puis
  `Config::from_raw`) ; un thème intégré passe avant un fichier du même nom.

## Présentation et plateformes

- Dans l'écran des réglages sous macOS, écrire « Cmd » au lieu de « Super »
  (affichage seulement : la configuration accepte déjà `Cmd`).
- Presse-papiers : la sélection primaire de Linux viendra plus tard.
- Mises à jour : `Applied::OnQuit` demande un `run_pending_installer()`
  appelé à la fermeture de l'app.
- `OpenedSession.missing_preferred` : dire dans le panneau que le shell
  préféré n'a pas été trouvé et lequel a été ouvert.
- Clavier (présentation) : envoyer Tab, Entrée et les blancs comme touches
  nommées, jamais comme `Key::Char` (l'aller-retour texte ne vaut que pour
  les caractères visibles et l'espace).
- Configuration : les noms d'actions (`keys.copy`) sont sensibles à la casse,
  comme les clés TOML. Signaler (information) une action qui finit sans
  aucun raccourci alors que l'utilisateur ne l'a pas demandé (exemple :
  `paste = "Ctrl+Shift+C"` reprend le seul raccourci de copy).
- Comparer les noms (profils, thèmes) de la même façon partout.

## Rendu de la grille (jalon 4)

Relevé à la revue du 3b.

- Atlas des glyphes : plein à sa taille maximale (2048 px, ou la limite du
  GPU), il refuse les nouveaux glyphes (non dessinés, un avertissement par
  atlas). Ajouter une éviction LRU (par image d'utilisation) pour que les
  glyphes rares laissent la place.
- Caractères de cadre et blocs (U+2500–259F) et triangles Powerline :
  les dessiner nous-mêmes (rectangles et triangles à la taille exacte de
  la cellule) au lieu de la police. L'avance entière (taille de police
  ajustée au 3b) supprime les joints horizontaux, pas les verticaux : la
  hauteur de cellule est arrondie au-dessus de celle du glyphe.
- Fait au 4b : cadres, blocs et Powerline dessinés (`procedural.rs`).
  L'éviction LRU vaut aussi pour l'atlas couleur des emoji (RGBA, de 256
  à 2048 px).

## Polices (relevé au 4b)

- Graphèmes : `Cell` ne porte qu'un `char`. Séquences ZWJ (👨‍👩‍👧),
  drapeaux, teintes de peau, marques combinantes et sélecteur de variation
  U+FE0F : seul le premier caractère est dessiné. Une table de graphèmes
  à part (indice dans la cellule) est déjà prévue (« Grille »).
- Ligatures : hors périmètre de la v1 (brief).
- Les octets des polices du système sont prêtés le temps d'un appel
  (`SystemFonts::with_data`) : fontdb projette le fichier à chaque
  rastérisation d'un glyphe absent de l'atlas, sans copie. La projection
  durable (`make_shared_face_data`) est `unsafe`, interdite dans nos
  crates. Si le coût se voit (police principale du système, texte CJK
  abondant), une projection gardée demanderait une petite crate à part
  autorisée à l'`unsafe`, ou une copie des petites polices.
- La couverture (cmap) de chaque face est indexée au chargement, sur le
  fil des polices : `covering` ne fait plus que des recherches
  dichotomiques, sans lecture de fichier.
- Le gras « réel » d'une famille est une face de poids ≥ 600 (SemiBold
  compte) ; l'italique, toute face non droite au poids le plus proche.
- Revue du 4b, pour plus tard :
  - une icône qui déborde dans la cellule suivante est dessinée par-dessus
    le curseur bloc posé sur ce blanc ;
  - avec `font_family`, la première image utilise l'embarquée puis bascule
    (un éclair de police et un redimensionnement du PTY au démarrage) ;
  - après un changement de taille, la géométrie de la souris garde les
    anciennes cellules jusqu'à l'image suivante (un événement) ;
  - mélange prémultiplié (`PREMULTIPLIED_ALPHA_BLENDING`) plutôt que la
    division dans le shader, si les bords d'emoji le demandent ;
  - `with_data` : fontdb projette les fichiers avec de l'`unsafe` interne ;
    sous Unix, un fichier tronqué pendant la projection donne un SIGBUS.
    « Sans unsafe dans nos crates » ne veut pas dire sans risque.

## Mémoire (relevé au 4b, 22/12/2026)

Release, Radeon 780M (GPU intégré), fenêtre par défaut, invite affichée,
mesure à 12 s (`Get-Process` : WS / privé). Le tas Rust vient de la
feature `memstats` de l'app (`cap`, allocateur compté).

- Tas Rust : 5,4 Mo à la première image, 5,7 Mo à l'invite (dont l'index
  de couverture des polices : 103 000 plages, 807 Kio). Le reste est au
  pilote et au runtime GPU.
- Avant : Vulkan 305 / 282 Mo, DX12 334 / 311, GL 130–149 / 138–146.
- Les blocs de mémoire GPU de wgpu (préréglage `Performance` : 128 à
  256 Mo) sont, sur un GPU intégré, de la mémoire privée du processus.
  `MemoryHints::MemoryUsage` (8 à 64 Mo) : Vulkan 120 / 102 Mo, DX12
  154 / 134 Mo, soit ≈ 180 Mo de moins. Adopté.
- `Manual` à 4–16 Mo : encore ≈ 5 Mo de moins ; pas retenu (au plancher
  de gpu-allocator, gain faible).
- Historique 10 000 lignes contre 0 : aucune différence à l'invite
  (alacritty alloue au fil de l'eau).
- `WGPU_VALIDATION=1` en release : aucune différence (pas de couches de
  validation installées) ; l'instance est maintenant explicitement sans
  drapeaux en release.
- Reste ≈ 95 Mo privés sous Vulkan : pilote AMD (compilateur de shaders,
  tampons de commandes), runtime Vulkan, chaîne d'échange. Pistes, non
  faites : chaîne d'échange `Fifo` à 2 images au lieu de `Mailbox` (à
  mesurer, quelques Mo à la taille de la fenêtre) ; GL par défaut sur les
  GPU intégrés (≈ 140 Mo mais démarrage et pilotes moins sûrs) ; viser
  < 50 Mo demande sans doute un autre backend que Vulkan/DX12 ou un
  pilote plus sobre, à rediscuter avec le brief.

## Branchement (jalon 3c)

Relevé à la revue du 3a, à traiter en branchant clavier, fenêtre et session.

- Clavier, AltGr : l'heuristique de `encode_char` (Ctrl+Alt avec un texte
  imprimable différent de la touche → le texte seul) vise Windows. Sous
  macOS, Ctrl+Option produit aussi un texte : faux positif possible. Fixer
  une politique `option_as_alt` (Option envoie `ESC` + touche, ou le
  caractère composé), réglable, et ne pas appliquer l'heuristique AltGr
  hors Windows.
- Clavier, dispositions non latines : Ctrl+C en cyrillique arrive avec
  `Key::Char('с')` ; `control_byte` ne le connaît pas. Retomber sur la
  touche physique (`physical_key` de winit, disposition US) pour les
  combinaisons Ctrl/Alt.
- `TermModes` ne porte que `app_cursor`. Manquent : pavé numérique
  application (`APP_KEYPAD`), collage entre crochets (`BRACKETED_PASTE`,
  pour `write` du collage), focus (`FOCUS_IN_OUT`) et souris
  (`MOUSE_*`, `SGR_MOUSE`). Les publier comme `app_cursor` (bits de
  l'`AtomicU8` après chaque paquet).
- `Notify` : le fil d'analyse notifie une fois par paquet traité ; sous un
  flot continu cela fait des milliers d'appels par seconde. La présentation
  doit regrouper (drapeau atomique « déjà prévenu », remis à zéro au dessin,
  puis un seul `EventLoopProxy::send_event`).
- Événements du `Term` encore ignorés par l'écouteur : `ColorRequest`
  (OSC 4/10/11 : répondre avec les couleurs du thème) et
  `TextAreaSizeRequest` (CSI 14 t : taille en pixels). Y répondre par
  `PtyWrite` une fois le thème et la taille des cellules connus.
- macOS : lancer le shell de connexion (`-l`, ou `argv[0]` préfixé de `-`)
  pour lire `.zprofile` ; la détection pourrait lire `/etc/shells` plutôt
  que de deviner dans le `PATH`.
- Curseur : `Cursor` n'a pas de largeur ; sur un caractère large, le
  dessiner sur deux cellules en lisant le drapeau `WIDE` de sa cellule.
- Encodage VT, lacunes connues : Alt+Maj+Tab (envoie `ESC [ Z` sans `ESC`
  de tête), F13–F24 (rien n'est envoyé), mode LNM (Entrée devrait envoyer
  `\r\n` quand il est actif).
- Fermeture : sous Unix, SIGHUP au groupe puis SIGKILL après 2 s ; une
  session fermée est rapportée « tuée » (`code: None`) partout. Un code
  Windows (NTSTATUS) est gardé bit à bit : l'afficher en hexadécimal quand
  il est négatif (`0xC000013A` pour Ctrl+C).

Relevé à la revue du 3b (rendu de la grille) :

- Images egui seules (survol, barre de titre) : ne pas refaire
  `Quads::build_with_retry` ni `write_buffer` quand la génération de la
  grille et la zone (origine, taille, métriques) n'ont pas changé.
- `build_instances` appelle `cell_colors` deux fois par cellule (fonds puis
  glyphes) : fusionner les deux passes, ou garder les couleurs résolues.
- Recherche des glyphes : `HashMap` avec SipHash à chaque cellule. Passer à
  FxHash, ou une table directe pour l'ASCII imprimable × 4 styles.
- Préchauffer l'atlas avec l'ASCII imprimable × 4 styles à l'ouverture et
  après un changement d'échelle (pas de rastérisation pendant les
  premières images).
- Ne jamais redimensionner la session à une zone dégénérée : fenêtre
  réduite (taille nulle), zone plus petite qu'une cellule. Garder la
  dernière taille valide.
- Échelle : la taille de la police suit `window.scale_factor()`, la zone
  de la grille suit `pixels_per_point` d'egui. Dériver les deux du même
  `pixels_per_point` (le zoom d'egui, Ctrl +/−, les désaccorde sinon), ou
  couper le zoom clavier d'egui (il avalerait ces touches).
- Poids du texte : si le texte paraît trop fin ou trop gras (surface non
  sRGB, mélange linéaire du masque), appliquer une courbe gamma/contraste
  à l'opacité dans le shader.
- Curseur creux (contour) quand la fenêtre n'a pas le focus.
- Polices de repli et emoji en couleur : aujourd'hui, un glyphe en couleur
  ne garde que son opacité (dessiné dans la couleur du texte) et un
  caractère absent de la police n'est pas dessiné (`漢字` de la
  démonstration).

## Démarrage et branchement (jalon 4)

Relevé à la revue du 3c et de l'optimisation du démarrage.

- Fin du processus : un signal à part, qui ne passe pas par le
  regroupement de `Notify` (aujourd'hui, une fenêtre sans image réarme le
  réveil à chaque événement pour ne pas manquer la fin).
- GPU : écarter les adaptateurs « Dozen » (Vulkan sur D3D12, logiciel de
  traduction) quand Vulkan est essayé en premier sous Windows.
- GPU : DXC pour le repli DX12 (FXC compile les shaders d'egui en 250 ms
  environ).
- Fil d'ouverture du shell : le joindre à la fermeture de l'app (ou
  rattacher les shells à un job object) pour qu'aucun processus ne survive
  si l'app se ferme pendant l'ouverture.
- `keymap::route` : injecter le prédicat `implemented` pour que ses tests
  ne dépendent pas des actions réellement faites ; supprimer le test
  garde-fou `aucune_action_n_est_encore_implementee` quand les actions
  arrivent.
- Fenêtre créée invisible et montrée après la première image : à vérifier
  sur de vraies machines sous Wayland, X11 et macOS (premier `present`
  d'une fenêtre cachée, activation au premier plan).

## Historique, sélection et souris (jalon 4a)

Relevé en faisant le 4a ; reste à faire.

- Défilement automatique quand on tire une sélection au-delà du haut ou
  du bas de la grille (aujourd'hui, le point est borné à la vue).
- Sélection primaire de Linux (copie à la sélection, collage au clic du
  milieu) ; le clic du milieu n'est pas utilisé hors souris suivie.
- Avertissement avant un collage multiligne (le collage encadré protège
  déjà les shells qui le demandent).
- Barre de défilement graphique (seule l'étiquette « ↑ n / total » existe).
- ConPTY : un programme en mode texte (cmd, `echo`) qui demande le suivi de
  la souris (`?1000h`) n'est pas relayé par ConPTY ; le collage encadré
  (`?2004h`) l'est, et ConPTY demande lui-même le focus (`?1004h`). Les
  programmes qui lisent la souris par l'API console (ou via WSL) restent à
  vérifier à la main.
- Le pointeur tenu (appui sur la grille) est abandonné quand la fenêtre
  perd le focus ou qu'un relâché arrive hors de la grille
  (`Pointer::cancel`) : les boutons tenus pour l'application lui sont
  rapportés relâchés.
- Sous X11, le presse-papiers (`SystemClipboard`) sert le texte copié tant
  qu'il existe : il vit autant que la fenêtre ; un gestionnaire de
  presse-papiers le garde après la fermeture.

Relevé à la revue du 4a (pour plus tard) :

- Gros collages : écrivain par morceaux, file bornée (budget en octets)
  vers le fil d'écriture, plafond de taille ou confirmation au-delà.
- Souris rapportée pendant qu'on est remonté dans l'historique : ramener
  la vue en bas à un appui rapporté (les coordonnées visent la vue, pas
  l'écran de l'application).
- Presse-papiers : les appels (lecture, écriture) hors du fil de
  l'interface (X11 et Wayland peuvent attendre le propriétaire).
- Double-clic : prendre le délai du système (Windows `GetDoubleClickTime`,
  réglages GNOME/KDE, macOS) au lieu de 400 ms fixes.
- Collage mis en file pendant l'ouverture : rejoué selon les modes du
  terminal ouvert, donc sans collage encadré si le shell ne l'a pas encore
  demandé ; avertir ou le garder jusqu'à la première invite.
- GPU sous Windows : un Vulkan logiciel (llvmpipe, SwiftShader, Dozen)
  peut passer devant un DX12 matériel ; écarter les adaptateurs
  `DeviceType::Cpu` (et Dozen) avant de retenir Vulkan.

## Jalon 4c (réglages)

- Poids du texte : la couverture des glyphes passe par `TEXT_GAMMA`
  (1,8, `grid_renderer.rs`), choisi par l'utilisateur contre Windows
  Terminal avec une police de 12 points. En faire un réglage (par exemple
  `font.gamma`), lu comme `font.size`.
  Les masques dessinés par nous (`KIND_MASK`) et les emoji n'y passent
  pas.
- `font.family` : brancher la valeur du TOML sur `Config::font_family`
  (au 4b, la variable de débogage `SHELLING_UNICORNS_FONT` la remplit ;
  fait au 4c, la variable est retirée).
  La taille changée par Ctrl+= / Ctrl+- n'est pas enregistrée.

## Configuration (relevé au 4c)

- Police configurée (`font.family`) : elle n'arrive qu'avec le chargement
  des polices du système en fond (≈ 1,5 s ici, dont 160 ms pour l'index
  de couverture) ; d'ici là, la police embarquée s'affiche, puis la grille
  change de police (éclair). Pas corrigé : résoudre la famille seule
  (base fontdb sans l'index) ne gagnerait que ≈ 10 %. Piste : un fil qui
  ne cherche que cette famille, avec un événement dédié, avant l'index.
- Corrigé à la revue du 4c : un config.toml illisible relu à chaud
  (syntaxe, fichier verrouillé) garde les réglages en cours ; les
  problèmes de `[keys]` portent la ligne de l'action fautive.
- Réponses OSC 4/10/11/12 : les couleurs du thème, pas celles qu'un
  programme a changées par OSC (l'écouteur ne lit pas le `Term`).
- macOS : avec `option_as_alt = "none"`, Option seule est encore envoyée
  comme Alt (ESC devant) par notre encodage : il faudrait savoir quel côté
  est pressé (winit le donne par `KeyLocation`) pour n'envoyer Alt que du
  côté réglé. À vérifier sur un Mac.
- Surveillance : si le dossier de configuration est supprimé pendant que
  l'app tourne, la surveillance n'est pas réarmée quand il revient
  (relancer l'app).
- Pas de taille maximale pour config.toml et les thèmes (un fichier énorme
  est lu en entier), et tous les thèmes sont lus à chaque relecture ; on
  pourrait ne lire que celui choisi.
- `close_on_exit` changé à chaud ne vaut pas pour un panneau déjà terminé
  (la politique s'applique au moment de la fin ; commentaire corrigé).
- Couleurs changées par un programme (OSC 4/10/11 en écriture) : ni
  affichées, ni rapportées (les réponses donnent celles du thème).
- Message des nombres : un nombre que Rust ne relit pas (entier hors
  d'i64, `1_000.5`…) donne « nombre attendu, nombre trouvé » ; à préciser.
- Couverture des polices : les sous-tables Unicode sont maintenant
  additionnées, format 13 (plusieurs codes vers un glyphe, polices
  « dernier recours ») compris : une telle police couvrirait tout.
- Fenêtre de réglages graphique (unicorns-ui) : plus tard. Profils
  multiples : v0.2.

## Jalon 4d (saisie et curseur)

### Comportements retenus

- Clignotement : seuls les quads du curseur sont réécrits
  (`GridRenderer::patch`, ≤ 4 instances), sans reconstruire la grille. Un
  seul prédicat (`blink::BlinkClock::state`) : clignotant, visible, sans
  composition IME, au focus, session en cours (pas derrière une session
  finie ou en échec), fenêtre non réduite (demandé en dernier : appel au
  système). La phase repart allumée à chaque frappe, sortie du shell,
  texte validé et reprise du focus. La boucle compare la phase dessinée à
  la phase due (`blink::wake`).
- Bogue trouvé en mesure et corrigé : `about_to_wait` recalculait
  l'échéance du clignotement après son passage et ne demandait jamais
  l'image (réveil toutes les 530 ms pour rien).
- Le curseur est creux jusqu'au premier `Focused(true)` : la première image
  le montre creux même si la fenêtre a le focus.
- IME : la composition se dessine au curseur, même caché (DECTCEM : il
  garde sa case, `Cursor.in_view`), jamais à une case hors de la vue ;
  composer dans l'historique remonté ramène la vue en bas. Trop longue
  pour finir au bord droit, elle recule ; plus large que la grille, elle
  montre le côté du curseur de l'IME (`cursor_range` de `Preedit`).
- Pavé numérique en mode application (DECKPAM) : sous Windows et Linux,
  Verr Num donne des chiffres et la touche décimale envoie son texte
  (comme xterm, ressource `numLock`) ; Entrée et les opérateurs prennent
  la séquence SS3. macOS (sans Verr Num) : tout le pavé en SS3, la touche
  décimale d'après la touche physique (`n`).
- Touche morte puis Entrée, Retour arrière, Échap ou Tab : Windows donne à
  la touche nommée le texte `^\r` (déduit de `keyboard.rs` de winit et de
  `ToUnicode`, pas observé au clavier) ; l'accent part avant la touche.
- U+00A0 produit par Espace avec un modificateur part comme une espace.
- F13–F24 suivent xterm (F1–F12 avec Maj). Alt + lettre non latine envoie
  ESC et la lettre physique (Maj+Alt : la majuscule) ; AltGr (Ctrl+Alt)
  garde le texte.
- macOS : Option du côté non réglé (`option_as_alt`) n'est pas Alt ; le
  côté se décide avant `to_input`. Vérifié par `cargo clippy --target
  aarch64-apple-darwin` seulement.
- Marge `[window] padding` en points, arrondie en pixels ; l'estimation de
  la grille avant la première image la retire aussi. Une valeur hors
  bornes au rechargement revient au défaut 4, pas à la valeur précédente
  (comme les autres réglages relus).
- Le curseur réglé (`[cursor]`) est renvoyé à la session à son ouverture
  (rechargement pendant l'ouverture).

### Mesures (release, Windows 11, 22–23/12/2026)

Lancements sans saisie simulée, configuration dans un dossier de mesure
(`SHELLING_UNICORNS_CONFIG_DIR`), `RUST_LOG=info,presentation=debug`,
arrêt par PID.

- Démarrage jusqu'au « shell affiché », runs alternés master / 4d :
  6500 / 5211, 4915 / 3349, 3365 / 2792 ms (le premier de chaque binaire
  à froid ; une série précédente : master 2072 et 2165, 4d 2009 et 1994).
  Pas de régression visible, bruit important.
- Mémoire (working set / privée) : master 113,5–122 / 101,7–103,3 Mo ;
  4d 113,1–123 / 102,7–105 Mo (≈ +1 à 2 Mo privés).
- Au repos, réglages par défaut : 0 image en 5 s (master et 4d).
- `cursor.blink = true`, au focus (donné par le système au lancement) :
  19 images pour 19 basculements en 10 s, une image par basculement,
  aucune reconstruction des quads pour clignoter (une en 10 s, sur une
  sortie de ConPTY). Réduite : 0 image en 10 s. Sans focus : 0 image.
- Après les corrections de la revue (f062930) : démarrage 2859, 2877,
  2874 ms ; working set 121–122 Mo, privée 101,9–104,5 Mo ; repos 0 image
  en 5 s ; clignotement au focus 19 images pour 19 basculements en 10 s,
  réduite 0 image en 10 s ; 4 reconstructions des quads dans tout le run
  (démarrage, texte du shell, réduction), aucune pour clignoter.
- Marge rechargée à chaud : 4 → 40 donne une grille de 102 × 27 →
  94 × 25 ; 99 est signalé et 4 est gardé.

### Vérifications à la main

1. IME japonaise (et Google Japanese Input, IME coréenne) : かな puis
   conversion ; composition soulignée au curseur, curseur masqué ; Entrée
   valide sans Entrée au shell, Échap annule ; une composition longue en
   fin de ligne recule et reste visible ; composer après avoir remonté
   l'historique ramène la vue en bas.
2. Touches mortes AZERTY : ^e → ê, ¨i → ï, ^ Espace → ^, ^z → ^z,
   ^^ → ^^, ^ puis Entrée → « ^ » puis Entrée, ^ puis Retour arrière.
3. Pavé : Verr Num allumé, dans vim et dans zsh avec oh-my-zsh (DECKPAM)
   les chiffres tapent des chiffres ; + - * / et Entrée du pavé dans une
   application qui lit les SS3.
4. Disposition russe : Ctrl+C interrompt, Alt+ф → ESC a, Maj+Alt+Ф →
   ESC A ; AZERTY : AltGr+à → @. bépo : AltGr+Espace donne une espace.
5. Curseur : `[cursor] style = "bar"`, `"underline"` à chaud ; `blink =
   true` : ≈ 19 basculements en 10 s au focus, arrêt sans focus, réduite,
   ou quand le shell est fini ; rallumé en revenant sur la fenêtre ;
   contour sans focus ; `printf '\e[?25l'` le cache ; sur 漢, deux
   cellules ; `printf '\e[6 q'` puis `'\e[0 q'` revient au réglage.
6. Marge : `[window] padding = 12` à chaud ; sélection et IME suivent ;
   99 : avertissement, 4 gardé.
7. F13–F24 si le clavier les a ; Maj+Tab et Alt+Maj+Tab.
8. macOS (non essayé) : Option de chaque côté selon `option_as_alt`, pavé
   en SS3 sous DECKPAM.

### Pour plus tard

- `cell_width` ne connaît pas toutes les plages d'emoji : la largeur d'une
  composition avec emoji peut être fausse.
- Pavé avec Ctrl ou Alt : pas de SS3 modifié (`ESC O 5 p`…), le texte part.
- Maj+F13 (F13 est déjà F1 avec Maj : Maj n'ajoute rien).
- Les segments de la composition (soulignés différents, conversion en
  cours) ne sont pas dessinés : un seul souligné.
- IME coréenne et Google Japanese Input à essayer à la main.
- Le test GPU de `GridRenderer::patch` se saute sans adaptateur (CI) :
  le vérifier sur une machine avec GPU.
- `Ime::Enabled` n'est pas suivi (seule la composition non vide compte).
- IME sous Wayland et macOS non essayée ; le clignotement n'a pas de
  délai d'arrêt après inactivité.

## Jalon 4e (bancs d'essai)

Mesures en release, Windows 11, Radeon 780M (GPU intégré, Vulkan),
écran à 165 Hz, 23/12/2026. Configuration dans un dossier de mesure
(`SHELLING_UNICORNS_CONFIG_DIR`), aucune saisie simulée, arrêt par PID.

### Démarrage

`scripts/mesure-demarrage.ps1 -ConfigDir <dossier> [-Command prog,args] [-Runs 5]`
relève les jalons `démarrage :` du journal (`info`, ms depuis le début du
processus) et la mémoire 3 s après le texte. Médianes de 5 lancements :

| Jalon (ms) | défaut (pwsh + profil) | `-e pwsh -NoLogo -NoProfile` | `-e cmd` |
| --- | ---: | ---: | ---: |
| configuration lue | 4 | 5 | 4 |
| processus lancé | 113 | 135 | 67 |
| premiers octets du programme | 132 | 163 | 83 |
| polices du système chargées | 181 | 228 | 173 |
| adaptateur GPU prêt | 304 | 386 | 296 |
| première image présentée | 328 | 411 | 318 |
| première image avec du texte du programme | 2786 | 843 | 318 |
| fenêtre montrée | 384 | 467 | 356 |
| working set / privée (Mo) | 132 / 106 | 131 / 105 | 126 / 106 |

- **Part de l'app** (jusqu'à « fenêtre montrée ») : 355 à 470 ms, au-dessus
  des 300 ms visés. Avec cmd, le texte du shell est dans la première image
  (318 ms) : le shell est prêt avant le GPU.
- **Part du shell** : pwsh sans profil met ≈ 700 ms de plus que la
  fenêtre à écrire son invite (démarrage de .NET). « Texte » est la
  première cellule non blanche, pas une invite prête : avec le profil de
  l'utilisateur (≈ 7 s à lui seul), c'est son premier affichage, à 2,3 à
  4,5 s ; l'invite vient plus tard. Le terminal n'y est pour rien : le processus
  est lancé à ≈ 110 ms, sur son fil, pendant que le GPU s'ouvre.
- Où va le temps de l'app (`-Log 'info,presentation=debug'`, `-e cmd`,
  3 lancements) :
  1. `surface.configure` (création de la chaîne d'échange Vulkan par le
     pilote AMD) : 170 à 290 ms. Le reste de la configuration de la
     surface (défauts, capacités) : 1 ms.
  2. L'instance wgpu (chargeur Vulkan, couches et ICD du registre) : 90 à
     115 ms.
  3. `set_visible(true)` jusqu'au retour : 35 à 60 ms ; la création de
     la fenêtre (cachée) : 18 à 24 ms ; le device : 22 à 30 ms.
  egui, unicorns-ui, l'atlas, les pipelines et la première image (egui
  + grille + présentation) font ensemble ≈ 30 ms.
- Autres backends (`WGPU_BACKEND`, `-e cmd`, médianes de 3) : DX12 fenêtre
  montrée à 473 ms (GPU prêt à 291, mais la première image à 435 :
  compilation FXC des shaders), 160 / 143 Mo ; GL 498 ms (GPU prêt à 209,
  première image à 457), 125 / 140 Mo. Vulkan reste le plus rapide.
- Pas de gain simple : les deux postes lourds sont dans le pilote et le
  chargeur Vulkan. Pistes, non faites (refonte de l'initialisation) :
  créer l'instance wgpu sur un fil dès le début de `main`, en parallèle
  de la boucle et de la fenêtre (≈ 100 ms au mieux, mais l'instance
  demande aujourd'hui le handle d'affichage de la fenêtre) ; montrer la
  fenêtre avant la configuration de la surface, avec un fond peint par
  le système (au prix de l'éclair évité au jalon 4) ; mesurer si
  `PresentMode::Immediate` ou une autre latence de chaîne d'échange
  raccourcit `configure` sur ce pilote.

### `cat` de 100 Mo

`scripts/mesure-cat.ps1 -Dir <dossier>` : `gros.txt` de 100 Mo (lignes
ASCII de 80 à 120 colonnes, une sur dix avec des couleurs SGR 256),
`-e cmd /c type gros.txt`, `close_on_exit = "always"`, 3 lancements ;
temps du lancement à la sortie du processus (démarrage compris, ≈ 0,4 s).

| run | total | débit | reçus (ConPTY) | images | écart max |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 | 62,9 s | 1,6 Mo/s | 104,2 Mo | 9662 | 24,0 ms |
| 2 | 60,7 s | 1,6 Mo/s | 104,2 Mo | 9329 | 55,6 ms |
| 3 | 76,2 s | 1,3 Mo/s | 104,2 Mo | 11587 | 19,7 ms |

Remesuré après la revue (la fin du processus n'est plus annoncée
qu'une fois sa sortie lue et analysée, voir plus bas ; le script marque
un lancement incomplet, reçu < taille du fichier) :

| run | complet | total | débit | reçus (ConPTY) | images | écart max |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 1 | oui | 62,6 s | 1,6 Mo/s | 109 210 138 o | 9684 | 18,9 ms |
| 2 | oui | 62,1 s | 1,6 Mo/s | 109 209 530 o | 9555 | 25,4 ms |
| 3 | oui | 59,9 s | 1,7 Mo/s | 109 209 276 o | 9275 | 17,9 ms |

- **Validité de la première série** : avec `close_on_exit = "always"`,
  l'app annonçait la fin dès le code de sortie, avant la fin de fichier
  du PTY ; un test (3000 lignes) a montré jusqu'à 17 octets analysés après
  l'annonce, et la sonde ≈ 540 octets entre le code de sortie et la fin
  de fichier. La première série avait reçu 104,2 Mio comme la seconde
  (≈ +4 % sur le fichier) : au plus la toute fin manquait, temps et débit
  restent valables (les deux séries concordent).
- **L'interface ne fige pas** : l'écart le plus long entre deux images
  pendant le flot est de 18 à 56 ms sur les deux séries (objectif :
  < 100 ms) ; ≈ 155 images par seconde (écran à 165 Hz).
- **Le débit est celui de ConPTY** : une sonde sans terminal (lecture
  brute du PTY de portable-pty, sans analyse ni rendu, `cmd /c type` ;
  `docs/superpowers/essais-api/conpty_debit.rs`)
  met 78 s pour le même fichier, et la session seule (analyse
  alacritty, sans fenêtre) 79 s. L'app n'ajoute rien de mesurable : le
  goulot est le ConPTY de Windows (conhost de `kernel32`), qui réécrit
  tout l'écran en VT (104,2 Mo reçus pour 100 Mo de fichier).
- Windows Terminal livre sa propre ConPTY (`OpenConsole.exe`, plus
  récente, et sans doute plus rapide : non mesuré ici) : l'objectif « au moins aussi vite que
  Windows Terminal » ne tiendra sans doute pas avec la ConPTY du
  système. Piste : portable-pty charge un `conpty.dll` posé à côté de
  l'exécutable (avec `OpenConsole.exe`), comme WezTerm ; les livrer
  (paquet NuGet `Microsoft.Windows.Console.ConPTY`, licence MIT) au
  jalon 5, puis remesurer. Pas essayé ici (binaires à télécharger et à
  livrer : décision de l'utilisateur).
- La comparaison avec Windows Terminal est à faire à la main : la
  commande est affichée par le script (`wt cmd /v:on /c "echo !time! &
  type … & echo !time! & pause"`, lire les deux heures ; avec `%time%`,
  comme dans le plan, cmd développe les deux à l'analyse de la ligne et
  affiche deux fois l'heure du début).

### Banc `criterion` de la grille

`RUSTC_WRAPPER= cargo bench -p infrastructure --bench grille` (release,
Ryzen de la machine de mesure ; `infrastructure::headless::HeadlessTerm` :
le `Term` d'alacritty et son analyseur, sans PTY ni fil) :

| banc | temps (médiane) | débit |
| --- | ---: | ---: |
| `analyse/texte` (4 Mo ASCII, lignes de 80 à 120 colonnes) | 70,2 ms | 57 Mio/s |
| `analyse/couleurs` (4 Mo, SGR 24 bits à chaque mot) | 40,4 ms | 99 Mio/s |
| `instantane/120x40` (copie de l'écran dans le `GridBuffer`) | 37,5 µs | — |

- L'analyse va 35 à 60 fois plus vite que ce que la ConPTY du système
  débite (≈ 1,5 Mo/s) : elle n'est pas le goulot du `cat`. Le débit en
  couleurs est plus haut en octets parce que les séquences SGR
  s'analysent plus vite que le texte qu'il faut écrire dans la grille.
- La copie d'un écran 120 × 40 coûte ≈ 40 µs par image (0,6 % d'une
  image à 60 Hz). Le banc n'a pas de verrou : l'attente du verrou du
  `Term` pendant un flot n'y est pas.

### Latence de frappe

Mesurée par l'app (`latence : …` à la fermeture, voir
`docs/verifications-v0.1.md`) : de la réception de la touche par la
fenêtre à la première image présentée après que le programme a écrit
(le compteur d'octets de la session a bougé). Pas mesurée ici : il faut
taper (aucune frappe simulée). Ce que la mesure ne voit pas : le délai du
système avant la fenêtre, et le balayage de l'écran après la
présentation ; une sortie sans rapport arrivée juste après la touche
(flot en cours) comptait comme l'écho : corrigé à la revue, une touche
frappée moins de 50 ms après les derniers octets n'est plus mesurée, et
aucune mesure ne dépasse 1 s. La mesure part de la **dernière** touche
en attente (un mot de passe puis Entrée mesure Entrée, pas la première
lettre ; le plan disait la première). Un programme en mise à jour
synchronisée (DECSET 2026) retient ses images : la mesure va jusqu'à
l'image qui montre la réponse, donc inclut cette retenue. L'IME (texte
validé) n'est pas mesurée, seulement les touches.

### Bilan des objectifs de la v0.1 (Windows 11, Radeon 780M)

| Objectif (`docs/BRIEF.md`) | Mesure | État |
| --- | --- | --- |
| < 50 Mo de RAM, un onglet | working set 126–132 Mo, privée 104–106 Mo (Vulkan) ; tas Rust ≈ 5,7 Mo (relevé du 4b) | **pas tenu** : le reste est au pilote et au runtime GPU |
| Fenêtre et shell prêts < 300 ms | fenêtre montrée à 355 ms (cmd), 384 ms (pwsh), 467 ms (pwsh sans profil) ; texte de cmd dans la première image (318 ms) ; invite de pwsh sans profil à 843 ms | **pas tenu** pour l'app (+55 à +170 ms selon le lancement) ; le shell en plus dépend du shell |
| `cat` de 100 Mo sans figer, ≥ Windows Terminal | écart max 18–56 ms (pas de gel) ; 1,3–1,7 Mo/s, la limite de la ConPTY du système | **sans figer : tenu** ; vitesse : **à mesurer par l'utilisateur** contre Windows Terminal, probablement pas tenu sans ConPTY livrée |
| Latence touche → écran < 16,7 ms | instrumentée (`latence :`) | **à mesurer par l'utilisateur** |
| vim, htop, less, tmux corrects | liste `docs/verifications-v0.1.md` | **à vérifier à la main** sur les trois OS |

Décomposition et pistes chiffrées :

- **Mémoire** (privée ≈ 105 Mo sous Vulkan) : tas Rust ≈ 6 Mo, le reste
  au pilote AMD, au runtime Vulkan et à la chaîne d'échange (voir
  « Mémoire », 4b). GL : 125 Mo de working set, 140 Mo privés ici (pas
  mieux). Pistes : mesurer sur un GPU dédié et sous Linux/macOS (Metal),
  où le pilote pèse autrement ; une chaîne d'échange à 2 images ; viser
  < 50 Mo de mémoire **privée hors pilote GPU** serait déjà tenu. À
  trancher avec le brief.
- **Démarrage** : l'app est à ≈ 355 ms, dont ≈ 270 ms dans le GPU
  (instance Vulkan ≈ 100 ms, chaîne d'échange ≈ 180 ms) et ≈ 45 ms pour
  montrer la fenêtre ; tout le reste (configuration, fenêtre, police,
  egui, première image) tient en ≈ 70 ms. Gains possibles : l'instance
  sur un fil dès `main` (≈ −100 ms) ; montrer la fenêtre avant la
  surface (≈ −180 ms perçus, éclair à gérer). Le shell : pwsh avec
  profil (≈ 7 s chez l'utilisateur) et sans (≈ 0,7 s) domine ; cmd est
  prêt avant la fenêtre.
- **`cat`** : l'analyse (57–99 Mio/s au banc) et le rendu (≈ 155 images/s,
  copie d'écran ≈ 40 µs) ont de la marge ; la ConPTY du système plafonne
  à ≈ 1,5 Mo/s. Piste : livrer `conpty.dll` + `OpenConsole.exe`
  (portable-pty les charge s'ils sont à côté de l'exécutable).

### Relu au 4e

- « Démarrage et branchement (jalon 4) » : rien de cette liste n'est fait
  au 4e (fin de processus, Dozen, DXC, fil d'ouverture, keymap, fenêtre
  invisible restent ouverts) ; le démarrage est maintenant mesuré par
  jalons (`scripts/mesure-demarrage.ps1`). La fenêtre invisible puis
  montrée est dans la liste de vérification macOS et Linux.
- « Pour plus tard » (4d) : inchangé ; l'IME coréenne et Google Japanese
  Input sont dans la liste de vérification.
- Nouveau, pour plus tard : `--help` et `--version` n'écrivent rien de
  visible en release sous Windows (pas de console : `AttachConsole`
  demanderait de l'`unsafe` ou une dépendance) ; la ligne `latence :` ne
  compte pas l'IME.

### Décisions de l'utilisateur (23/12/2026)

- Mémoire : objectif du brief révisé à **< 150 Mo privés** (≈ 105 mesurés).
- Démarrage : objectif révisé à **fenêtre affichée en < 500 ms**, sans le
  chargement du shell (300–470 ms mesurés).
- ConPTY récente : essayée avant de décider. NuGet
  `Microsoft.Windows.Console.ConPTY` 1.25.261218001 (`conpty.dll` et
  `OpenConsole.exe` x64 posés à côté d'une copie de l'exécutable ;
  portable-pty les charge depuis le dossier de l'exe). `cat` de 100 Mo,
  3 runs complets : 59,7 / 100,0 / 66,2 s (1,7 / 1,0 / 1,5 Mo/s), écart
  max 18–36 ms ; 100,01 Mo reçus au lieu de 104,2 (c'est bien elle qui
  sert). **Aucun gain** : on ne la livre pas. Le plafond est côté hôte de
  console (`type` de cmd vers une console), pas dans l'app. La
  comparaison avec Windows Terminal reste à faire à la main.
- Liste de vérification macOS et Linux : faite par l'utilisateur, avant
  le jalon 5.
