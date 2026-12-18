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
