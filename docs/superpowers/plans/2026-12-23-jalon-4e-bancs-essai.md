# Jalon 4e — Bancs d'essai et objectifs de la v0.1

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**But :** mesurer, de façon reproductible, les cinq objectifs de la v0.1 (`docs/BRIEF.md`, lignes 13–17), écrire le banc `criterion` de la grille et la liste de vérifications à la main pour les trois OS. Corriger ce qui se corrige sans décision ; les objectifs qui ne tiennent pas (mémoire, démarrage) sont **mesurés et documentés, pas modifiés** : c'est à l'utilisateur de trancher.

**Architecture :** instrumentation journalisée (cible `presentation`, niveau `debug` sauf mention), une option de ligne de commande `-e` (programme et arguments, comme alacritty) analysée par une fonction pure de `domain`, un banc `criterion` dans `infrastructure/benches`, des scripts PowerShell dans `scripts/` et un document `docs/verifications-v0.1.md`.

**Pile :** l'existant (winit 0.30, wgpu 30, egui 0.38, alacritty_terminal 0.26, portable-pty 0.9), plus `criterion` 0.5 en dev-dependency d'`infrastructure` (les dev-dependencies sont libres pour `check-architecture.sh`).

---

## Règles pour tout le jalon

- Préfixer cargo par `RUSTC_WRAPPER=` (sccache absent). Fin de messages de commit : `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Fins de ligne LF.
- Pas de `unwrap()` hors tests (le code de banc compte comme hors tests : `expect` avec un message, ou `?`). Pas d'`unsafe`.
- **Ne jamais écrire dans `%APPDATA%\shellingUnicorns`** : lancer l'app avec `SHELLING_UNICORNS_CONFIG_DIR` pointant dans le dossier de travail donné par le contrôleur.
- **Pas de frappes ni de clics simulés, pas de mise au premier plan de fenêtres** (l'utilisateur est au poste). Ne lancer ni Windows Terminal ni d'autre app à fenêtre que la nôtre. N'arrêter que les PID que l'on a lancés.
- Portes à la fin de chaque tâche : `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `bash scripts/check-architecture.sh`.

---

### Tâche 1 : option `-e` (programme et arguments au lancement)

Sert aux mesures (`-e cmd /c type gros.txt`, `-e pwsh -NoProfile`) et à l'usage courant (`shelling-unicorns -e htop`).

**Fichiers :**
- Créer : `crates/domain/src/launch.rs` (+ `pub mod launch;` dans `lib.rs`)
- Modifier : `crates/app/src/main.rs`, `crates/presentation/src/lib.rs` (`Services`), le chemin d'ouverture de session dans `presentation` (là où `pick_profile` / `OpenSession` choisit le profil)

**Comportement :**
- `shelling-unicorns` sans argument : comme aujourd'hui.
- `shelling-unicorns -e <programme> [args…]` (ou `--command`) : tout ce qui suit `-e` est le programme et ses arguments, tels quels (y compris des arguments qui commencent par `-`). Le profil lancé s'appelle du nom de fichier du programme, sans dossier de départ (le dossier personnel, comme les profils détectés).
- `-e` sans programme, ou un argument inconnu avant `-e` : message d'erreur sur la sortie d'erreur et code de sortie 2 (en release sans console, l'erreur est aussi journalisée au niveau `error`).
- `--help` / `-h` : l'usage, code 0. `--version` / `-V` : la version, code 0.

- [ ] **Étape 1 : tests du domaine (rstest)**

```rust
// crates/domain/src/launch.rs
//! La ligne de commande : rien, ou un programme à lancer à la place du shell.

use crate::profile::Profile;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// Le shell de la configuration (ou du système).
    Shell,
    /// `-e programme args…`
    Command(Profile),
    Help,
    Version,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LaunchError {
    #[error("-e attend un programme")]
    MissingProgram,
    #[error("argument inconnu : {0}")]
    Unknown(String),
}

/// Lit les arguments, sans le nom du binaire.
pub fn parse_args<I, S>(args: I) -> Result<Launch, LaunchError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{ /* … */ }

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn parse(args: &[&str]) -> Result<Launch, LaunchError> {
        parse_args(args.iter().copied())
    }

    #[test]
    fn sans_argument_le_shell() {
        assert_eq!(parse(&[]), Ok(Launch::Shell));
    }

    #[rstest]
    #[case::court(&["-e", "cmd", "/c", "type", "x.txt"])]
    #[case::long(&["--command", "cmd", "/c", "type", "x.txt"])]
    fn e_prend_tout_le_reste(#[case] args: &[&str]) {
        let Ok(Launch::Command(p)) = parse(args) else { panic!("commande attendue") };
        assert_eq!(p.program, "cmd");
        assert_eq!(p.args, vec!["/c", "type", "x.txt"]);
        assert_eq!(p.name, "cmd");
        assert_eq!(p.cwd, None);
    }

    #[test]
    fn les_tirets_apres_le_programme_sont_a_lui() {
        let Ok(Launch::Command(p)) = parse(&["-e", "pwsh", "-NoProfile", "--help"]) else {
            panic!("commande attendue")
        };
        assert_eq!(p.args, vec!["-NoProfile", "--help"]);
    }

    #[rstest]
    #[case::windows(r"C:\Program Files\PowerShell\7\pwsh.exe", "pwsh.exe")]
    #[case::unix("/usr/bin/htop", "htop")]
    fn le_nom_est_celui_du_fichier(#[case] program: &str, #[case] name: &str) {
        let Ok(Launch::Command(p)) = parse(&["-e", program]) else { panic!("commande attendue") };
        assert_eq!(p.name, name);
        assert_eq!(p.program, program);
    }

    #[test]
    fn e_seul_est_une_erreur() {
        assert_eq!(parse(&["-e"]), Err(LaunchError::MissingProgram));
    }

    #[rstest]
    #[case::aide(&["--help"], Launch::Help)]
    #[case::aide_court(&["-h"], Launch::Help)]
    #[case::version(&["--version"], Launch::Version)]
    #[case::version_court(&["-V"], Launch::Version)]
    fn aide_et_version(#[case] args: &[&str], #[case] expected: Launch) {
        assert_eq!(parse(args), Ok(expected));
    }

    #[test]
    fn argument_inconnu() {
        assert_eq!(parse(&["--frobnicate"]), Err(LaunchError::Unknown("--frobnicate".into())));
    }
}
```

Le nom de fichier se prend sur `/` **et** `\` (le domaine n'a pas `Path` multi-plateforme : couper à la dernière occurrence de l'un ou l'autre), sans retirer l'extension.

- [ ] **Étape 2 :** lancer les tests, les voir échouer ; implémenter `parse_args` ; les voir passer.
- [ ] **Étape 3 :** brancher. `main.rs` appelle `parse_args(std::env::args().skip(1))` avant tout (Help/Version : écrire sur la sortie standard et sortir ; erreur : sortie d'erreur + `log::error!` + `std::process::exit(2)` — la journalisation doit être initialisée avant). `Services` reçoit `command: Option<Profile>` ; quand il est `Some`, l'ouverture de session lance ce profil au lieu de choisir parmi les shells détectés (la détection n'est pas faite du tout). `close_on_exit` s'applique comme pour un shell. Un test de `presentation` (ou d'`application` si le choix y vit) vérifie que la commande l'emporte sur `config.shell`.
- [ ] **Étape 4 :** portes, commit `feat: -e lance un programme à la place du shell`.

---

### Tâche 2 : jalons du démarrage journalisés

Objectif du brief : « Fenêtre affichée et shell prêt en moins de 300 ms ». Aujourd'hui on n'a qu'un total jusqu'au « shell affiché » (2 à 3 s avec le profil pwsh de l'utilisateur, ≈ 7 s de profil hors terminal).

**Fichiers :** `crates/presentation/src/window.rs` (et là où arrivent les événements de session), `crates/app/src/main.rs`.

- [ ] **Étape 1 :** journaliser au niveau **info**, une seule fois chacun, le temps depuis `Services::started` (`started.elapsed()` en ms, une décimale), avec un préfixe commun `démarrage :` pour être filtrés par un script :
  1. `démarrage : configuration lue` (existe déjà sous une autre forme : garder le message actuel et ajouter celui-ci)
  2. `démarrage : adaptateur GPU prêt` (backend et nom de l'adaptateur dans le message)
  3. `démarrage : première image présentée`
  4. `démarrage : fenêtre montrée` (après `set_visible(true)`)
  5. `démarrage : processus lancé` (le PTY ouvert, le programme démarré)
  6. `démarrage : premiers octets du programme`
  7. `démarrage : première image avec le texte du programme` (la première image présentée après les premiers octets)
  8. `démarrage : polices du système chargées` (le fil des polices fini)

  Si certains existent déjà en `debug`, les passer en `info` avec ce préfixe plutôt que de doubler.
- [ ] **Étape 2 :** écrire `scripts/mesure-demarrage.ps1` : lance le binaire release N fois (paramètre, défaut 5) avec `RUST_LOG=info`, `SHELLING_UNICORNS_CONFIG_DIR` = un dossier passé en paramètre (obligatoire, jamais le vrai dossier), et des arguments optionnels passés à `-e` ; attend la ligne 7 dans la sortie d'erreur (timeout 30 s), lit aussi la mémoire (working set et privée, `Get-Process`) 3 s après, arrête **le PID lancé**, et affiche un tableau (une ligne par run, une colonne par jalon, puis médiane). En release, le binaire est sans console : rediriger la sortie d'erreur avec `Start-Process -RedirectStandardError` fonctionne avec `windows_subsystem = "windows"` (à vérifier ; sinon écrire le journal dans un fichier via une variable `SHELLING_UNICORNS_LOG_FILE` lue par `main.rs`, en ajoutant cette variable).
- [ ] **Étape 3 :** mesurer en release, 5 runs chacun : (a) défaut (pwsh avec profil), (b) `-e pwsh -NoLogo -NoProfile`, (c) `-e cmd`. Noter les médianes dans `docs/superpowers/notes-jalons-3-4.md`, section « Jalon 4e », avec la décomposition (part de l'app jusqu'à la fenêtre montrée, part du shell).
- [ ] **Étape 4 :** si la part de l'app (jusqu'à « fenêtre montrée », ou jusqu'à « première image avec le texte » avec cmd) dépasse 300 ms, chercher où va le temps (un `debug` par étape de `resumed` : création de la fenêtre, instance, adaptateur, device, surface, pipelines, atlas) et noter les trois postes les plus lourds. **Ne pas** refondre l'initialisation dans ce jalon : seulement les gains simples (moins de 1 h chacun, sans risque) ; les autres vont dans les notes.
- [ ] **Étape 5 :** portes, commit `feat: étapes du démarrage journalisées, script de mesure`.

---

### Tâche 3 : `cat` de 100 Mo sans figer

Objectif : « `cat` d'un fichier texte de 100 Mo sans figer l'interface, et au moins aussi vite que Windows Terminal ».

**Fichiers :** `crates/presentation/src/window.rs`, `scripts/mesure-cat.ps1`.

- [ ] **Étape 1 :** dans la boucle d'images, suivre l'écart le plus long entre deux images présentées **pendant qu'il arrive de la sortie** (au moins un `Notify` entre les deux) et le journaliser au niveau `info` à la fin du programme (`flot : N Mo reçus en T ms, X images, écart max E ms`). Compter les octets reçus du PTY : si la session ne l'expose pas, ajouter un compteur (`AtomicU64`) côté `infrastructure` exposé par un accesseur du port de session (ajouter la méthode au trait, avec la fausse session des fakes), **sans** coût par octet notable (un `fetch_add` par lecture).
- [ ] **Étape 2 :** `scripts/mesure-cat.ps1` : génère (une seule fois, dans un dossier passé en paramètre) `gros.txt` de 100 Mo de lignes de texte ASCII variées de 80 à 120 colonnes (avec quelques séquences de couleur SGR, une ligne sur dix), puis lance notre binaire release avec `-e cmd /c type <fichier>` (Windows) — `close_on_exit` à `always` dans le config.toml du dossier de mesure — et mesure le temps jusqu'à la sortie du processus, 3 runs, plus la ligne `flot :` du journal. Le script **affiche** (sans l'exécuter) la commande équivalente pour Windows Terminal, à lancer par l'utilisateur : `Measure-Command { wt -w new cmd /c type <fichier> }` ne mesure pas la fin du rendu ; proposer plutôt `wt cmd /c "echo %time% & type <fichier> & echo %time% & pause"` et la lecture des deux heures à l'écran.
- [ ] **Étape 3 :** mesurer, noter dans les notes (débit en Mo/s, écart max). Si l'écart max dépasse 100 ms (l'interface « fige »), chercher la cause (verrou du `Term` tenu par le fil de lecture, instantané trop long) et la corriger si c'est simple ; sinon la noter.
- [ ] **Étape 4 :** portes, commit `feat: mesure du flot (octets, écart entre images), script cat 100 Mo`.

---

### Tâche 4 : latence de frappe

Objectif : « touche → caractère à l'écran en moins d'une image à 60 Hz » (16,7 ms). On ne peut pas simuler de frappes : on instrumente, et l'utilisateur tape.

**Fichiers :** `crates/presentation/src/window.rs` (+ un petit module pur `latency.rs` si la logique le mérite).

- [ ] **Étape 1 :** au `KeyboardInput` qui envoie des octets au PTY, garder `Instant` de la touche (la plus ancienne non servie). À la première image **présentée** après qu'une sortie du programme est arrivée depuis cette touche, journaliser au niveau `debug` (`latence : touche → image E ms`) et l'ajouter à un petit résumé (nombre, médiane, p95, max) journalisé au niveau `info` à la fermeture. Logique pure testée (rstest) : une touche puis une sortie puis une image → une mesure ; une image sans sortie → rien ; deux touches avant la sortie → une mesure depuis la première ; une touche sans écho (sortie jamais arrivée) puis une autre → la première est oubliée au bout de 1 s.
- [ ] **Étape 2 :** noter dans la liste de vérifications (tâche 6) l'étape « taper 10 s dans `cmd` et dans pwsh, fermer, lire la ligne `latence :` du journal » avec la commande exacte (`$env:RUST_LOG="info"; …` et où trouver le journal).
- [ ] **Étape 3 :** portes, commit `feat: latence touche → image mesurée`.

---

### Tâche 5 : banc `criterion` de la grille

Le brief nomme « `criterion` (banc d'essai de la grille) ».

**Fichiers :** `crates/infrastructure/Cargo.toml` (`[dev-dependencies] criterion = { version = "0.5", default-features = false }` + `[[bench]] name = "grille" harness = false`), `crates/infrastructure/benches/grille.rs`.

- [ ] **Étape 1 :** trois bancs, sur les types publics d'`infrastructure` (`TermGrid` ou ce qui encapsule le `Term` d'alacritty ; lire `term_grid.rs` pour l'API) :
  1. `analyse/texte` : nourrir 4 Mo de texte ASCII avec fins de ligne (débit en octets, `Throughput::Bytes`).
  2. `analyse/couleurs` : 4 Mo avec SGR 24 bits à chaque mot.
  3. `instantane/120x40` : copier l'écran plein dans un `GridBuffer` (ce que fait chaque image).
- [ ] **Étape 2 :** `RUSTC_WRAPPER= cargo bench -p infrastructure --bench grille` en release ; noter les résultats dans les notes. `cargo clippy --workspace --all-targets` compile les bancs : pas d'`unwrap`.
- [ ] **Étape 3 :** vérifier que `cargo test --workspace` ne lance pas les bancs longs (criterion en mode test ne fait qu'une itération : ok).
- [ ] **Étape 4 :** portes, commit `test: banc criterion de la grille (analyse, instantané)`.

---

### Tâche 6 : liste de vérifications sur les trois OS

**Fichiers :** créer `docs/verifications-v0.1.md`.

- [ ] **Étape 1 :** un document à cocher, une section par OS (Windows 11, macOS, Linux X11 et Wayland), chaque point avec la commande exacte et le résultat attendu. Reprendre les vérifications à la main des notes (4a, 4b, 4c, 4d), et ajouter :
  - vim (couleurs 24 bits, `:set mouse=a`, écran alternatif), htop (souris), less (défilement, recherche), tmux (Linux/macOS : panneaux, souris) ;
  - Unicode et emoji (`echo 漢字 👍🏽 ╔═╗`), sélection, copier-coller, collage encadré ;
  - fin de processus (`exit`) selon `close_on_exit`, et shell introuvable (`shell = "nexistepas"`) → message et boutons ;
  - redimensionnement, Ctrl+= / Ctrl+- / Ctrl+0, configuration à chaud ;
  - les mesures : `scripts/mesure-demarrage.ps1`, `scripts/mesure-cat.ps1` (et leur équivalent à la main sous macOS/Linux : `time shelling-unicorns -e cat gros.txt`), la latence (tâche 4).
- [ ] **Étape 2 :** le relier depuis `README.md` s'il a une section développement.
- [ ] **Étape 3 :** commit `docs: vérifications à la main de la v0.1 sur les trois OS`.

---

### Tâche 7 : bilan des objectifs

**Fichiers :** `docs/superpowers/notes-jalons-3-4.md` (section « Jalon 4e »).

- [ ] **Étape 1 :** un tableau : objectif du brief → mesure (Windows 11, Radeon 780M) → tenu / pas tenu / à mesurer par l'utilisateur. Pour la mémoire et le démarrage, la décomposition (pilote GPU, profil pwsh) et les pistes chiffrées. **Ne pas modifier `docs/BRIEF.md`.**
- [ ] **Étape 2 :** relire la section « Démarrage et branchement (jalon 4) » et « Pour plus tard » des notes : marquer ce que le 4e a fait.
- [ ] **Étape 3 :** portes complètes, build release, commit `docs: bilan des objectifs de la v0.1 (4e)`.
