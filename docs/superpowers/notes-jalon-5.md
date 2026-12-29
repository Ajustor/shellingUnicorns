# Notes du jalon 5

## Jalon 5

Relevées pendant les tâches 4 à 8 (mises à jour automatiques) et leur revue
de sécurité.

### Comportements à connaître

- **« Redémarrer maintenant »** relance l'exécutable avec les arguments
  d'origine (`-e` et `-d` gardés). Le terminal relancé démarre dans le
  dossier courant **du processus**, pas dans celui où le shell s'était
  déplacé (`cd` dans le shell ne change pas le dossier du terminal).
- **MSI : `/passive` et pas `/quiet`** (écart avec le brief). `/quiet`
  échouerait sans élévation sur une installation par machine ; `/passive`
  affiche la demande UAC et une barre de progression. Le script attend que
  toutes les fenêtres de l'app (même chemin, même session) soient fermées,
  revérifie le SHA-256 du `.msi` juste avant `msiexec`
  (`$env:SystemRoot\System32\msiexec.exe`), n'en lance qu'un par version
  (mutex `Local\shellingUnicorns-update-<version>`, marque
  `%TEMP%\shellingUnicorns-update-<version>.tried` valable 10 minutes : une
  seule demande UAC même avec plusieurs fenêtres), puis relance l'app après
  « Redémarrer maintenant » quelle que soit l'issue (UAC refusé : 1602). Une
  simple fermeture ne relance rien.
- **Après un retour en arrière**, l'état `rolled-back X` force `notify` tant
  que la version lancée est plus ancienne que X : une version corrigée plus
  récente est seulement **annoncée** (pastille « disponible », lien vers le
  site) jusqu'à une installation à la main. La version qui a planté (ou une
  plus ancienne) n'est jamais réinstallée (`may_replace`). `config.toml`
  n'est jamais réécrit.
- **Essai d'une version** : le processus qui commence un essai tient un
  verrou du système sur `<exe>.update-trial-<version>` toute sa vie. Un autre
  lancement ne revient en arrière que si l'état dit `started`, que personne
  ne tient ce verrou **et** que le lancement date de plus de 20 s (dans un
  sens ou dans l'autre : deux horloges). L'essai est validé à la première
  image présentée **ou** quand la fenêtre est montrée (lancée réduite, GPU
  qui réessaie).
- **Verrou du remplacement** `<exe>.update-lock` : verrou du système
  (`File::try_lock`), rendu par le système si le processus meurt ; plus de
  logique de verrou périmé. Le retour en arrière le prend aussi. Le fichier
  reste sur le disque (vide), comme `<exe>.update-trial-<version>`.
- **`.old`** n'est jamais remplacé par une version pas encore validée :
  pendant un essai (`pending`/`started`), un correctif remplace seulement
  l'exécutable et `.old` reste la dernière version qui a marché.
- Avant tout remplacement ou retour, l'app vérifie que l'exécutable visé est
  bien celui en cours (`canonicalize(current_exe()) == canonicalize(exe)`) :
  sous Linux, après un premier remplacement, `current_exe()` ne se résout
  plus et rien n'est remplacé une seconde fois dans le même processus.
- La sortie de l'app ferme le passage des installations : elle attend un
  remplacement en cours, et aucun ne commence ensuite.

### Pour les tâches suivantes (fait aux tâches 9 à 12)

- **Tâche 9** : la ressource de version de l'exe est posée par `build.rs`
  (FileVersion, ProductVersion depuis `CARGO_PKG_VERSION`) ; rien n'en
  dépend.
- **Tâche 10** : aucun marqueur installé par le MSI ; l'app reconnaît
  l'installation MSI par son chemin.
- **Tâche 12** : `release.yml` refuse le bouche-trou (étape
  « Refuse the placeholder public key ») **et**, par
  `scripts/sign-manifest.py` sur une sonde (étape « Check the update
  signing key »), un secret dont la moitié publique n'est pas
  `update-signing-key.pub`. Les deux étapes tournent aussi au dry run.

## Publication (tâches 9 à 14)

Ces notes sont ici et non dans `notes-jalons-3-4.md` comme le disait le
plan (tâche 14) : le jalon 5 a son propre fichier.

### Choix faits

- **Icône** : `scripts/make_icon.py` (Pillow) reprend les étapes 1, 2 et 4
  de dictatingUnicorns ; le micro devient une fenêtre de terminal à
  l'invite `>_`. Régénérer :
  `python scripts/make_icon.py ../browsingUnicorns/assets/icon.png assets/icon.png assets/icon.ico <aperçu.png> assets/icon-64.rgba`.
  `assets/icon-64.rgba` (64 × 64, RGBA brut) sert à la fenêtre, à la
  barre des tâches (Windows) et à la barre de titre : pas de décodeur PNG
  dans la présentation. Intégrée avant l'accord de l'utilisateur sur
  l'aperçu : à retoucher s'il le demande.
- **Version de l'exe** : `FileDescription` vaut « shellingUnicorns »
  (c'est le nom que montre le Gestionnaire des tâches).
- **MSI, runtime Visual C++** : l'exe n'importe que `VCRUNTIME140.dll`
  (`objdump -p` ; le reste du CRT est l'UCRT de Windows). Seul
  `vcruntime140.dll` est livré, pas `msvcp140*` ni `vcruntime140_1`
  (question 5 du plan toujours ouverte : CRT statique proposé).
- **MSI, interface** : `WixUI_FeatureTree` en français (`-culture fr-FR`),
  licence MIT en RTF (`packaging/windows/licence.rtf`, tirée de
  `LICENSE`), `UpgradeCode` neuf. `build-msi.ps1` prend `-UiExtension`
  (chemin de `WixToolset.UI.wixext.dll`) pour construire sans l'extension
  globale.
- **`sign-manifest.py`** vérifie en plus la signature avec la clé du
  fichier `.pub` (pas seulement la clé tirée du secret).
- **Conteneur Linux de `release.yml`** : `git curl ca-certificates
  build-essential pkg-config file cmake clang perl`, sans paquet `-dev` :
  `wayland-sys` est en `dlopen`, `xkbcommon-dl` et `x11-dl` chargent à
  l'exécution. Seul le dry run le confirme.
- **PATH** : le MSI ajoute `INSTALLFOLDER` à la fin du PATH du système
  (`Environment`, retiré à la désinstallation) ; `install.ps1` ajoute son
  dossier au PATH de l'utilisateur s'il n'y est pas (lu et écrit en
  `REG_EXPAND_SZ`, puis annonce du changement par une variable
  d'utilisateur posée puis retirée).
- **`install.ps1` pendant que l'app tourne** : l'exe en cours est renommé
  (`shelling-unicorns.exe.replaced-<guid>`) avant que le nouveau prenne
  son nom ; essayé sur un faux exe en cours (copie de `PING.EXE`) dans le
  scratchpad, pas sur le vrai script. `install.sh` copie à côté puis
  renomme par-dessus (`mv -f`).
- **`install.ps1` sans BOM** (comme dictatingUnicorns) : essayé ici,
  `iex` d'un texte qui commence par U+FEFF (ou par `ï»¿`, le BOM lu en
  Latin-1) échoue sur la première ligne, dans pwsh 7 (erreur qui arrête
  tout le script) comme dans Windows PowerShell 5.1. Garder le BOM
  dépendrait de `irm` qui le retire, ce qu'on ne peut pas vérifier sans
  le site. Risque restant : si GitHub Pages sert le `.ps1` sans
  `charset`, Windows PowerShell 5.1 peut afficher les accents des
  messages de travers ; le script marche quand même. À regarder à la
  tâche 15.
- **MSI de même version** : `AllowSameVersionUpgrades="yes"` (le MSI du
  dry run et celui de la release sont tous deux 0.1.0) ; `wix msi
  validate` donne l'avertissement ICE61 attendu.
- **Identité Linux** : `WM_CLASS` / `app_id` = `shellingUnicorns`
  (`with_name` de winit, X11 et Wayland lisent le même champ), et
  `StartupWMClass=shellingUnicorns` dans le `.desktop` d'`install.sh`.
- **`build.rs`** : en CI (`CI` défini), un échec du compilateur de
  ressources fait échouer la compilation (pas d'exe de release sans
  icône ni version) ; en local, un avertissement.
- **Job `site` de la CI** : construit le site sans secret, avec la clé
  d'essai, et vérifie que la signature refuse la clé d'essai pour la clé
  du dépôt (bouche-trou ou vraie clé).

### Relevés (release, Windows 11, Radeon 780M, `-e cmd`, 3 lancements)

Fenêtre montrée à 332 ms (médiane ; 356 au 4e), privée 111 Mo (106 au
4e), working set 128 Mo. Sous les objectifs révisés (< 500 ms, < 150 Mo).
Avec le bouche-trou, le fil des mises à jour ne démarre pas : le journal
des mesures (`updates = "off"`) dit « mises à jour : pas de clé publique
dans ce binaire, aucune mise à jour possible ». Le cas `automatic` avec
le bouche-trou n'a pas été lancé ici (pas d'app hors `off`) : il est
couvert par le code (`updates::start` ne regarde pas la politique) et
par les tests de `manifest`.

### Ce qui reste

- Pas de vérification à la demande (pas de fenêtre de réglages en v0.1).
- « Redémarrer maintenant » relance dans le dossier du processus, pas
  dans celui où le shell s'est déplacé.
- Une erreur de mise à jour est seulement journalisée (pas de pastille).
- Binaire macOS non signé (Gatekeeper), pas de bundle `.app`.
- CI macOS (« Tâche 0 » du plan) : rouge depuis le 4c, toujours pas
  corrigée faute du nom du test qui échoue. Elle bloque l'étape 3 de la
  tâche 15 (CI verte sur les trois OS).
- Questions ouvertes 1 à 6 du plan : choix par défaut appliqués.
