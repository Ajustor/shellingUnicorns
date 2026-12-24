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
  verrou du système sur `<exe>.update-trial` toute sa vie. Un autre
  lancement ne revient en arrière que si l'état dit `started`, que personne
  ne tient ce verrou **et** que le lancement date de plus de 20 s (dans un
  sens ou dans l'autre : deux horloges). L'essai est validé à la première
  image présentée **ou** quand la fenêtre est montrée (lancée réduite, GPU
  qui réessaie).
- **Verrou du remplacement** `<exe>.update-lock` : verrou du système
  (`File::try_lock`), rendu par le système si le processus meurt ; plus de
  logique de verrou périmé. Le retour en arrière le prend aussi. Le fichier
  reste sur le disque (vide), comme `<exe>.update-trial`.
- **`.old`** n'est jamais remplacé par une version pas encore validée :
  pendant un essai (`pending`/`started`), un correctif remplace seulement
  l'exécutable et `.old` reste la dernière version qui a marché.
- Avant tout remplacement ou retour, l'app vérifie que l'exécutable visé est
  bien celui en cours (`canonicalize(current_exe()) == canonicalize(exe)`) :
  sous Linux, après un premier remplacement, `current_exe()` ne se résout
  plus et rien n'est remplacé une seconde fois dans le même processus.
- La sortie de l'app ferme le passage des installations : elle attend un
  remplacement en cours, et aucun ne commence ensuite.

### Pour les tâches suivantes

- **Tâche 9** : le script du MSI ne lit plus `VersionInfo.ProductVersion`
  (le mutex et la marque `.tried` le remplacent) ; la ressource de version
  de l'exe reste utile à l'explorateur, mais rien n'en dépend.
- **Tâche 10** : l'installation MSI est reconnue par le chemin (dans
  `%ProgramFiles%`, comparé sans la casse, chemins résolus) : aucun fichier
  marqueur à installer.
- **Tâche 12** : `release.yml` doit refuser la clé bouche-trou
  (`CLE-PUBLIQUE-A-FOURNIR`, pas déjà écrit dans le plan) **et** une clé
  publique qui ne correspond pas au secret `UPDATE_SIGNING_KEY`
  (`scripts/sign-manifest.py` le vérifie : le dry run doit passer par
  là). Pas fait aux tâches 4 à 8.
