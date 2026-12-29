# Jalon 5 — Publication (mises à jour, release, site, installeurs, icône) : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**But :** shellingUnicorns se publie comme les autres apps de la suite : version 0.1.0, `CHANGELOG.md`, mises à jour automatiques signées (Ed25519) qui ne redémarrent jamais le terminal d'elles-mêmes, retour à l'ancienne version si la nouvelle plante avant sa première image, icône, MSI avec l'entrée « Ouvrir shellingUnicorns ici » de l'explorateur, scripts d'installation en une ligne, site de téléchargement, workflows `release.yml` et `pages.yml`. Le jalon s'arrête **avant** le tag `v0.1.0` : tout est prêt et la CI est verte. L'utilisateur fait ensuite la liste macOS et Linux, pousse le tag, puis essaie la mise à jour `v0.1.1` (dernière tâche).

**Références :** `docs/BRIEF.md` (« Mise à jour automatique », « Site, release et installeurs », ligne « Mise à jour échouée » de « Gestion des erreurs », point 5 du « Plan de mise en œuvre », « Points ouverts ») ; `docs/superpowers/notes-jalons-3-4.md` (« Décisions de l'utilisateur (23/12/2026) » : la ConPTY récente **n'est pas livrée**) ; `docs/verifications-v0.1.md`. Le modèle est dictatingUnicorns 0.3.0 (`../dictatingUnicorns`), dont la chaîne de publication fonctionne :
- code : `crates/infrastructure/src/update/{mod,manifest,install}.rs`, `crates/infrastructure/update-signing-key.pub`, `crates/infrastructure/tests/fixtures/signed-latest.json`, `crates/app/src/updates.rs`, `crates/app/build.rs`, `crates/presentation/src/update_news.rs` ;
- outillage : `.github/workflows/{ci,release,pages}.yml`, `scripts/{build-msi.ps1,build-pages.py,build-site.sh,changelog.py,install.ps1,install.sh,make_icon.py,sign-manifest.py}`, `packaging/windows/main.wxs`, `pages/index.html`, `CHANGELOG.md`, `assets/`.

**Architecture :** le domaine (`update.rs`, `launch.rs`), le port `Updates`, le cas d'usage `CheckForUpdate` et `FakeUpdates` **existent déjà** (jalon 2) : on ne les recrée pas. Le jalon ajoute :
- au domaine, les règles pures de l'essai d'une version (`Trial`, `on_launch`, `effective_policy`) et l'option `-d` ;
- à l'infrastructure, l'adaptateur `PagesUpdates` (repris de dictatingUnicorns et adapté au port de shellingUnicorns), le fichier d'état de l'essai, l'installation (`.old`, MSI) ;
- à la présentation, la pastille de la barre de titre, la confirmation « Redémarrer maintenant » et l'effet `Updates` du rechargement à chaud ;
- à l'app, le fil des mises à jour, la garde du lancement (retour au `.old`), le MSI à la fermeture et le redémarrage demandé ;
- l'outillage de publication (scripts, workflows, WiX, site, icône).

**Pile :** l'existant, plus dans `infrastructure` : `ureq` 3 (feature `platform-verifier`), `sha2` 0.10, `aws-lc-rs` 1, `self-replace` 1.5, `serde` 1 (derive) et `serde_json` 1, `tempfile` 3 (déjà au workspace, passe en dépendance normale). Dans `app` : `winresource` 0.1 en build-dependency. Ce sont les versions du `Cargo.lock` de dictatingUnicorns (ureq 3.6.0, aws-lc-rs 1.19.0, self-replace 1.5.1, serde_json 1.0.157, sha2 0.10.9, winresource 0.1.x). **`sha2` 0.11 est sortie** : on garde 0.10, comme dictatingUnicorns (le brief dit « identique »). À revérifier au début de la tâche 5. WiX 5.0.2 (outil dotnet) et son extension `WixToolset.UI.wixext` 5.0.2 pour le MSI. Pas de crate `semver` : le `Version` du domaine suffit, comme dans dictatingUnicorns.

---

## Questions ouvertes (à trancher par l'utilisateur, sans bloquer le jalon)

1. **Clé de réglage** : la demande parlait d'une table `[updates] policy = …`, mais `config.toml` a **déjà** la clé `updates = "automatic" | "notify" | "off"`, au premier niveau. Elle est lue (`parse.rs`), validée (`Config::from_raw`), commentée dans le modèle et testée depuis le jalon 4c. **Choix du plan : garder la clé existante**, sans rien casser. Pour passer à `[updates] policy`, il suffirait de changer `parse.rs` et `template.rs`, rien n'étant encore publié. À dire avant la tâche 7.
2. **Vérifier maintenant / version affichée** : le brief place la version et le bouton « vérifier » en bas d'une fenêtre de réglages, qui n'existe pas en v0.1 (Ctrl+, ouvre `config.toml`). **Choix du plan** : en v0.1, pas de vérification à la demande. La version reste lisible par `--version` et dans l'info-bulle de la pastille. La vérification à la demande viendra avec la fenêtre de réglages.
3. **Erreur de mise à jour** : le brief veut l'erreur « dans la carte Mises à jour ». Cette carte n'existe pas, et dictatingUnicorns se contente de journaliser (`log::warn!`) puis réessaie le lendemain. **Choix du plan : comme dictatingUnicorns.** Une pastille d'erreur serait facile à ajouter si l'utilisateur la veut.
4. **macOS Intel** : le brief demande macOS arm64 **et x64** ; dictatingUnicorns ne construit que l'arm64. **Choix du plan : comme dictatingUnicorns (arm64 seul).** Ajouter x64 coûte une ligne de matrice (`macos-latest`, `--target x86_64-apple-darwin`, chemin `target/x86_64-apple-darwin/release/`), un cas dans `asset_name` (`shellingUnicorns-macos-x64`), un dans `build-pages.py` et un dans `install.sh` (`Darwin-x86_64`). À dire avant la tâche 12.
5. **Runtime Visual C++** : dictatingUnicorns livre les DLL du CRT dans le MSI et installe `vc_redist` dans `install.ps1`, à cause de whisper.cpp. **Choix du plan : comme dictatingUnicorns.** Proposition : shellingUnicorns n'a pas de C++, et lier le CRT statiquement (`.cargo/config.toml`, `[target.x86_64-pc-windows-msvc] rustflags = ["-C", "target-feature=+crt-static"]`) supprimerait les DLL du MSI et le bloc du runtime d'`install.ps1`. À dire avant la tâche 10.
6. **Politique `off` puis réactivée** : dictatingUnicorns note la dernière vérification même quand la politique est `off`. Repasser à `automatic` attend alors jusqu'à 24 h. **Choix du plan : comme dictatingUnicorns.** Pour vérifier dans la minute, il suffirait de ne noter `last` qu'après une vraie vérification.

## Écarts relevés entre le brief et dictatingUnicorns (et choix faits)

| Sujet | Brief | dictatingUnicorns | Choix du plan |
| --- | --- | --- | --- |
| Retour au `.old` si plantage avant la première image (étape 6) | demandé | **absent** (aucun `.old` ni marqueur ; `self-replace` 1.5.1 ne garde pas l'ancien binaire : il le déplace puis l'efface à la sortie, voir `self-replace-1.5.1/src/windows.rs`) | **Code neuf** : copie `<exe>.old` avant le remplacement, fichier d'état `<exe>.update-state` **à côté de l'exécutable** (propre à chaque copie installée, hors `%APPDATA%`), règles pures dans le domaine (tâches 4, 6, 8). Remplacement de l'exécutable seulement ; une installation MSI ne revient pas en arrière ainsi (MajorUpgrade a déjà retiré l'ancienne). |
| Plusieurs instances | — | **une seule instance** (`single_instance.rs`) | Un terminal en a plusieurs, et « Ouvrir ici » en crée sans cesse. Chaque processus a son fil et sa garde. Règles (tâches 4, 6, 8) : un verrou `<exe>.update-lock` (création exclusive) pendant le remplacement ; pas de remplacement si l'état dit déjà `pending`/`started` pour cette version ou une plus récente (on annonce alors seulement « prête ») ; un `started` de moins de 20 s ne vaut pas plantage (une autre fenêtre démarre) ; le MSI attend que toutes les fenêtres soient fermées et ne s'installe pas deux fois. |
| Passage à `NotifyOnly` après ce retour | « passe la politique à NotifyOnly » | — | `config.toml` n'est jamais réécrit (c'est le fichier de l'utilisateur) : l'état `rolled-back X` force `NotifyOnly` tant que la version lancée est plus ancienne que X (`effective_policy`). |
| MSI | `msiexec /quiet` à la fermeture | `msiexec /passive` lancé à la fermeture, puis relance de l'app | `/passive`, comme dictatingUnicorns : `/quiet` échouerait sans élévation sur une installation par machine, alors que `/passive` affiche la demande UAC et une barre de progression. **Relance seulement après « Redémarrer maintenant »**, jamais après une simple fermeture (le terminal ne se rouvre pas tout seul). |
| Attente avant installation | — | attend la fin d'une dictée (`idle`, `wait`) | inutile ici : installer ne tue rien (effet au prochain lancement). `CheckForUpdate` de shellingUnicorns est déjà sans attente. |
| Port `Updates` | — | `download(&Release) -> ()`, `install() -> Applied` | celui de shellingUnicorns (`download -> Downloaded`, `install(Downloaded)`) : l'adaptateur s'y plie, pas l'inverse. |
| Dossier WiX | `wix/` | `packaging/windows/main.wxs` | `packaging/windows/`, comme dictatingUnicorns (le brief dit « repris de »). |
| Cibles | macOS arm64 **et x64** | macOS arm64 seulement | comme dictatingUnicorns (question 4). |
| Runtime Visual C++ | — | DLL du CRT livrées dans le MSI, `install.ps1` installe `vc_redist` | comme dictatingUnicorns (question 5 : CRT statique proposé). |
| Nom de l'exe installé | — | le MSI renomme en `dictatingUnicorns.exe` | **`shelling-unicorns.exe` partout** : MSI, `install.ps1`, `install.sh`, `.desktop`, menu contextuel, script de relance. C'est le nom que l'on tape dans un terminal. |
| Clé publique | — | le test de la fixture vérifie avec la clé **intégrée** | La fixture est signée par une **clé d'essai** versionnée. Aucun test ne dépend du contenu de `update-signing-key.pub`, et la vraie clé s'y pose sans toucher au code. |
| Premier contrôle | « au démarrage » | 20 s après le lancement, puis toutes les minutes on regarde si 24 h sont passées | comme dictatingUnicorns (20 s, 60 s). |
| Politique `off` puis réactivée | — | `last` noté même en `off` | comme dictatingUnicorns (question 6). |
| Chemin de l'exécutable | — | `current_exe()` à chaque usage | Capturé **une fois** au lancement et passé partout (`old_path`, état, relance) : sous Linux, `current_exe()` lit `/proc/self/exe`, qui finit par ` (deleted)` une fois le fichier remplacé. `self_replace` relit `current_exe()` lui-même, ce qui reste juste tant qu'il n'est appelé qu'une fois par processus (le fil s'arrête après une installation). |
| ConPTY récente | « Essayer d'abord » | — | Essayée au 4e : aucun gain. **Non livrée** (notes, 23/12/2026). Rien à ajouter au MSI. |

---

## Règles pour tout le jalon

- Préfixer cargo par `RUSTC_WRAPPER=` (pas de sccache) ; commandes shell préfixées par `rtk` (CLAUDE.md global). Git Bash, fins de ligne LF. Petits commits qui passent clippy chacun, messages terminés par `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. **Ne pas pousser.**
- Clean architecture : `domain` = std + `thiserror` ; `application` = `domain` + `crossbeam-channel` + `thiserror` ; HTTP, crypto, `self-replace`, `serde`, `tempfile` **seulement dans `infrastructure`** ; winit/wgpu/egui seulement dans `presentation` (et `app`). La présentation n'ajoute **aucune** crate (le canal des nouvelles est un `std::sync::mpsc`, l'icône est en RGBA brut). `bash scripts/check-architecture.sh` à chaque tâche, et à étendre si une crate apparaît dans `presentation`.
- TDD (rouge d'abord) sur le domaine, l'application et les fonctions pures de l'infrastructure et de la présentation. Pas d'`unwrap()` hors tests, `unsafe` interdit (pas d'`unsafe` non plus pour le menu contextuel ni pour l'icône).
- **Aucun appel réseau dans les tests.** `PagesUpdates::latest/download` ne sont pas testés en direct : seules les fonctions pures (`manifest::select`, `verify_digest`…) le sont.
- **Aucun test n'appelle `replace_binary` ni `restore_previous`** : ils remplaceraient l'exécutable de test. On teste les chemins (`old_path`) et les décisions (domaine).
- **Ne jamais écrire dans `%APPDATA%\shellingUnicorns`** : tests avec `tempfile`, essais de l'app avec `SHELLING_UNICORNS_CONFIG_DIR` dans le scratchpad. L'état de l'essai (`<exe>.update-state`) et le verrou sont à côté de l'exécutable : les essais de la garde se font sur une **copie** de l'exe dans le scratchpad, jamais sur `target/release`.
- Pas de frappe ni de clic simulés, pas de mise au premier plan de fenêtres. N'arrêter que ses propres PID. Ne rien installer sur la machine (MSI, `irm | iex`) : c'est une étape de l'utilisateur.
- Portes à la fin de chaque tâche :

```bash
cd /c/Users/alexa/dev/perso/tools/shellingUnicorns
rtk cargo fmt --all -- --check
RUSTC_WRAPPER= rtk cargo clippy --workspace --all-targets -- -D warnings
RUSTC_WRAPPER= rtk cargo test --workspace
bash scripts/check-architecture.sh
```

---

## Compléments du contrôleur (24/12/2026, à respecter dans toutes les tâches)

- **Tâche 0 — CI macOS rouge depuis le 4c.** Sur `master`, le job `Check (macos-latest)` échoue à `cargo test` (dee054c, f76755f, 6ac333a ; Ubuntu et Windows passent). Les journaux demandent d'être connecté : l'utilisateur colle le test qui échoue. La corriger dans ce jalon (`release.yml` construit sur macOS) avant les autres tâches si l'information est là, sinon dès qu'elle arrive.
- **Rien ne s'installe sur cette machine** : ni `msiexec`, ni `install.ps1`/`install.sh`, ni écriture dans le registre, ni installation de WiX ou d'un outil global. Le vrai `self_replace` n'est appelé par aucun test : le code d'installation prend le chemin de l'exe **en paramètre**, et les tests travaillent sur une copie dans un dossier temporaire.
- **Un test de bout en bout sans réseau**, par une couture de téléchargement (trait ou fonction injectée) et la clé d'essai : manifeste signé → choix de l'asset → octets → plafond de taille → SHA-256 → remplacement d'un faux exe dans un dossier temporaire → `.old` → fichier d'état `pending`. Plus les refus : signature fausse, SHA-256 faux, taille dépassée.
- **Fermé par défaut** : avec la clé bouche-trou, aucun manifeste n'est accepté et rien ne panique au démarrage (un `warn!`, l'app tourne). Une version **égale ou plus ancienne** est refusée (pas de rejeu d'un vieux manifeste signé). Tests.
- **La garde de l'essai ne vaut que pour le chemin qui ouvre une fenêtre** : `--help`, `--version` et une erreur d'usage sortent sans marquer `started` ni restaurer `.old`. Test.
- **Mesures** : les `config.toml` des dossiers de mesure (scripts `mesure-*.ps1`) écrivent `updates = "off"`, pour que le démarrage ne compte pas d'appel réseau.
- **Revue** : les tâches 4 à 8 (chemin de mise à jour) auront une revue centrée sur la sécurité (signature, rejeu, chemins, verrou, retour au `.old`).
- **Tâche 15, avant le tag `v0.1.0`**, en plus de la liste macOS/Linux : la latence de frappe relevée par l'utilisateur (chemin « fermer la fenêtre → ligne `latence :` » à confirmer) et la comparaison du `cat` de 100 Mo avec Windows Terminal (objectifs de la v0.1).
- **Icône** : montrer l'aperçu à l'utilisateur avant de l'intégrer à l'exe et au MSI.

### Tâche 1 : version 0.1.0, CHANGELOG, licence

**Fichiers :**
- Modifier : `Cargo.toml` (`[workspace.package] version = "0.1.0"`)
- Créer : `CHANGELOG.md` (format de dictatingUnicorns : Keep a Changelog, sections `## [X.Y.Z] - AAAA-MM-JJ`)
- Vérifier : `LICENSE` (MIT, existe déjà : titulaire et année)

- [ ] **Étape 1 :** passer la version du workspace à `0.1.0`. La première ligne `^version = ` de `Cargo.toml` doit rester celle de `[workspace.package]`, car `release.yml` et `pages.yml` la lisent avec `grep -m1 '^version = '`. Vérifier :

```bash
grep -m1 '^version = ' Cargo.toml   # version = "0.1.0"
RUSTC_WRAPPER= cargo run -q -p app -- --version   # shellingUnicorns 0.1.0 (debug : console)
```

- [ ] **Étape 2 :** écrire `CHANGELOG.md` :

```markdown
# Changelog

Les versions suivent [Semantic Versioning](https://semver.org/lang/fr/) ; ce
fichier suit [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/).

## [Unreleased]

## [0.1.0] - 2026-12-24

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
```

La date est à mettre à jour le jour du tag (tâche 15).

- [ ] **Étape 3 :** vérifier que l'entrée se lit (le script arrive à la tâche 11 ; on peut l'essayer dès maintenant avec celui de dictatingUnicorns) :

```bash
python ../dictatingUnicorns/scripts/changelog.py CHANGELOG.md v0.1.0
```

- [ ] **Étape 4 : portes, commit** `chore: version 0.1.0 et CHANGELOG`.

---

### Tâche 2 : option `-d` / `--working-directory` (domaine, TDD)

Sert au menu contextuel de l'explorateur (`shelling-unicorns.exe -d "%V"`) et à l'usage courant, comme `wt -d`. L'option se combine avec `-e` (`-d C:\src -e htop`). Tout ce qui suit `-e` reste au programme, `-d` compris.

**Fichiers :**
- Modifier : `crates/domain/src/launch.rs` (`Launch::Shell` porte un dossier, analyse en boucle des options avant `-e`, `USAGE`)
- Modifier : `crates/app/src/main.rs` (correspondances sur `Launch`)

**Comportement :**
- `-d <dossier>` / `--working-directory <dossier>` : le dossier de départ du shell, ou du programme de `-e`. Le domaine ne vérifie pas qu'il existe : la session le fait déjà et affiche « le dossier de départ « … » n'existe pas » dans la bande (`local_session.rs`, l. 278).
- Donné deux fois : le dernier l'emporte. Sans valeur, ou avec une valeur blanche : `LaunchError::MissingDirectory`.
- `-h` et `-V` gardent la priorité où qu'ils soient avant `-e`.
- **Racine d'un lecteur depuis l'explorateur** : `"%V"` vaut `"C:\"`, et la règle de Windows (une barre oblique inverse avant un guillemet l'échappe) fait arriver `C:"` dans `argv`. Un dossier qui finit par `"` est réparé en `\`, ce qui donne `C:"` → `C:\`. Aucun chemin Windows valide ne contient de `"`.
- Relatif : résolu par l'app contre le dossier courant (`std::path::absolute`), pas par le domaine.

- [ ] **Étape 1 : tests (rouges)** — remplacer `Launch::Shell` par `Launch::Shell { cwd: Option<PathBuf> }` et ajouter au module `tests` de `launch.rs` :

```rust
    #[test]
    fn sans_argument_le_shell() {
        assert_eq!(parse(&[]), Ok(Launch::Shell { cwd: None }));
    }

    #[rstest]
    #[case::court(&["-d", r"C:\src"], r"C:\src")]
    #[case::long(&["--working-directory", "/home/a/src"], "/home/a/src")]
    #[case::espaces(&["-d", r"C:\Mes documents"], r"C:\Mes documents")]
    fn d_donne_le_dossier_du_shell(#[case] args: &[&str], #[case] dir: &str) {
        assert_eq!(parse(args), Ok(Launch::Shell { cwd: Some(PathBuf::from(dir)) }));
    }

    #[test]
    fn d_puis_e_lance_le_programme_dans_le_dossier() {
        let Ok(Launch::Command(p)) = parse(&["-d", "/tmp", "-e", "htop", "-d"]) else {
            panic!("commande attendue")
        };
        assert_eq!(p.program, "htop");
        assert_eq!(p.args, vec!["-d"]);
        assert_eq!(p.cwd, Some(PathBuf::from("/tmp")));
    }

    #[test]
    fn e_sans_d_laisse_le_dossier_a_l_app() {
        let Ok(Launch::Command(p)) = parse(&["-e", "htop"]) else {
            panic!("commande attendue")
        };
        assert_eq!(p.cwd, None);
    }

    #[test]
    fn le_dernier_d_l_emporte() {
        assert_eq!(
            parse(&["-d", "/a", "-d", "/b"]),
            Ok(Launch::Shell { cwd: Some(PathBuf::from("/b")) })
        );
    }

    #[rstest]
    #[case::seul(&["-d"])]
    #[case::long_seul(&["--working-directory"])]
    #[case::vide(&["-d", ""])]
    #[case::blanc(&["-d", "  "])]
    fn d_sans_dossier_est_une_erreur(#[case] args: &[&str]) {
        assert_eq!(parse(args), Err(LaunchError::MissingDirectory));
    }

    #[rstest]
    #[case::racine("C:\"", r"C:\")]
    #[case::sous_dossier_normal(r"C:\src", r"C:\src")]
    fn la_racine_venue_de_l_explorateur_est_reparee(#[case] raw: &str, #[case] dir: &str) {
        assert_eq!(
            parse(&["-d", raw]),
            Ok(Launch::Shell { cwd: Some(PathBuf::from(dir)) })
        );
    }

    #[rstest]
    #[case::aide_apres_d(&["-d", "/a", "--help"], Launch::Help)]
    #[case::version_apres_d(&["-d", "/a", "-V"], Launch::Version)]
    fn aide_et_version_partout_avant_e(#[case] args: &[&str], #[case] expected: Launch) {
        assert_eq!(parse(args), Ok(expected));
    }

    #[test]
    fn d_sans_dossier_se_dit() {
        assert_eq!(
            LaunchError::MissingDirectory.to_string(),
            "-d attend un dossier"
        );
    }
```

Adapter les tests existants (`sans_argument_le_shell` remplacé ci-dessus ; `argument_inconnu` inchangé). Lancer `RUSTC_WRAPPER= rtk cargo test -p domain launch` : rouge.

- [ ] **Étape 2 : code.** `parse_args` boucle sur les options jusqu'à `-e`. `-d` prend la valeur suivante, que `repair_quoted_dir` passe à `PathBuf`. `-h` et `-V` rendent tout de suite ; `-e` construit le profil comme aujourd'hui avec `profile.cwd = cwd` ; tout autre argument donne `Unknown`.

```rust
/// `"C:\"` passé par l'explorateur arrive en `C:"` (le `\` a échappé le
/// guillemet) : un `"` final redevient `\`. Aucun chemin Windows n'en contient.
fn repair_quoted_dir(dir: &str) -> String {
    match dir.strip_suffix('"') {
        Some(head) => format!("{head}\\"),
        None => dir.to_string(),
    }
}
```

`USAGE` gagne la ligne `-d, --working-directory <dossier>   dossier de départ (du shell ou du programme de -e)` et l'usage `shelling-unicorns [-d <dossier>] -e <programme> [arguments…]`. Vert.

- [ ] **Étape 3 : `main.rs`.** `Launch::Shell { cwd }` : `cwd` est rendu absolu (`std::path::absolute`), puis passé à `Services::start_dir` (tâche 3 ; en attendant, un `let _ = cwd;` journalisé). `Launch::Command(profile)` : `profile.cwd` rendu absolu s'il est donné, sinon `current_dir()` comme aujourd'hui.

- [ ] **Étape 4 : portes, commit** `feat(domain): option -d/--working-directory, combinable avec -e`.

---

### Tâche 3 : le dossier de départ jusqu'à la session (application, présentation)

**Fichiers :**
- Modifier : `crates/application/src/use_cases/open_session.rs` (champ `start_dir`)
- Modifier : `crates/presentation/src/pane.rs` (`set_start_dir`, passé à `OpenSession`), `crates/presentation/src/lib.rs` (`Services::start_dir: Option<PathBuf>`), `crates/presentation/src/window.rs` (le transmettre au panneau comme `command`)
- Modifier : `crates/app/src/main.rs`

- [ ] **Étape 1 : test (rouge)**, dans `open_session.rs`. La fonction d'aide `open` des tests passe `start_dir: None` ; on ajoute :

```rust
    #[test]
    fn le_dossier_de_depart_remplace_celui_du_profil() {
        let mut factory = FakeSessionFactory::default();
        let mut detector = detector();
        detector.0[0].cwd = Some(PathBuf::from("/profil"));
        OpenSession {
            factory: &mut factory,
            detector: &detector,
            start_dir: Some(PathBuf::from("/explorateur")),
        }
        .execute(None, SIZE, Arc::new(CountingNotify::default()))
        .expect("une session ouverte");
        assert_eq!(
            factory.opened_profiles()[0].cwd,
            Some(PathBuf::from("/explorateur"))
        );
    }

    #[test]
    fn sans_dossier_de_depart_le_profil_garde_le_sien() {
        let mut factory = FakeSessionFactory::default();
        let mut detector = detector();
        detector.0[0].cwd = Some(PathBuf::from("/profil"));
        open(&mut factory, &detector, None).expect("une session ouverte");
        assert_eq!(factory.opened_profiles()[0].cwd, Some(PathBuf::from("/profil")));
    }
```

- [ ] **Étape 2 : code.** `pub start_dir: Option<PathBuf>` dans `OpenSession`. Dans `execute`, le profil choisi est cloné et reçoit `cwd = start_dir.clone().or(profile.cwd)`. `launch` (`-e`) n'y touche pas : le profil de `-e` porte déjà son dossier. Le panneau garde `start_dir`, pour les relances comprises. Vert.

- [ ] **Étape 3 :** test du panneau (`pane.rs`, avec `FakeSessionFactory`) : `set_start_dir(Some(dir))` puis ouverture, et le profil ouvert a ce `cwd`. Rouge puis vert.

- [ ] **Étape 4 : essai à la main**, en release avec `SHELLING_UNICORNS_CONFIG_DIR` dans le scratchpad, sans frappe simulée. Lancer `shelling-unicorns.exe -d C:\Windows -e cmd /c "cd & pause"` en arrière-plan, sortie d'erreur redirigée, `RUST_LOG=debug`. Le journal doit nommer le profil ouvert. Le contenu affiché est laissé à la liste manuelle. Arrêter le PID lancé.

- [ ] **Étape 5 : portes, commit** `feat: dossier de départ (-d) jusqu'à la session`.

---

### Tâche 4 : l'essai d'une nouvelle version (domaine, TDD)

Règles pures de l'étape 6 du brief : retour au `.old` si la nouvelle version plante avant sa première image, puis `NotifyOnly` pour cette version. Elles tiennent compte de **plusieurs instances** (chaque fenêtre est un processus, avec son fil et sa garde).

**Fichiers :**
- Modifier : `crates/domain/src/update.rs` (ajouts ; ne pas toucher à l'existant : `UpdatePolicy`, `Version`, `should_check`, `restart_needs_confirmation`)

**Cycle de l'état** (fichier `<exe>.update-state`, à côté de l'exécutable, une ligne ; les heures sont en secondes Unix) :
1. Le fil des mises à jour, sous le verrou `<exe>.update-lock`, copie l'exe en `<exe>.old`, le remplace, puis écrit `pending 0.1.1`.
2. Au lancement suivant, la 0.1.1 lit `pending 0.1.1` et écrit `started 0.1.1 <heure>` **avant** d'ouvrir la fenêtre.
3. Première image présentée : l'état est effacé et `.old` supprimé.
4. Un lancement de la 0.1.1 trouve `started 0.1.1 <heure>` :
   - plus de 20 s après : le lancement précédent a planté avant sa première image. Il remet `.old`, écrit `rolled-back 0.1.1` et relance l'ancienne version ;
   - moins de 20 s après : une autre fenêtre est en train de démarrer. Ne rien faire. Contrepartie : un plantage suivi d'une relance dans les 20 s replante une fois, et c'est la relance suivante qui revient en arrière.
5. Tant que l'app lancée est plus ancienne que la version notée `rolled-back`, `automatic` devient `notify`. Une version au moins aussi récente, installée à la main, efface l'état.
6. Une autre fenêtre (encore en 0.1.0) qui trouve une 0.1.1 ne remplace rien si l'état dit déjà `pending` ou `started` pour la 0.1.1 ou une plus récente : elle annonce seulement « prête » (sinon elle écraserait `.old` avec la 0.1.1).

- [ ] **Étape 1 : tests (rouges)**, à ajouter au module `tests` de `update.rs` :

```rust
    const T: u64 = 1_767_000_000;

    #[rstest]
    #[case("pending 0.1.1", Trial::Pending(v(0, 1, 1)))]
    #[case("started 0.1.1 1767000000\n", Trial::Started(v(0, 1, 1), T))]
    #[case(" rolled-back 1.2.3 ", Trial::RolledBack(v(1, 2, 3)))]
    fn l_etat_de_l_essai_se_lit(#[case] text: &str, #[case] expected: Trial) {
        assert_eq!(text.parse::<Trial>(), Ok(expected));
    }

    #[rstest]
    #[case(Trial::Pending(v(0, 1, 1)), "pending 0.1.1")]
    #[case(Trial::Started(v(0, 1, 1), T), "started 0.1.1 1767000000")]
    #[case(Trial::RolledBack(v(0, 1, 1)), "rolled-back 0.1.1")]
    fn l_etat_de_l_essai_s_ecrit(#[case] trial: Trial, #[case] expected: &str) {
        assert_eq!(trial.to_string(), expected);
        assert_eq!(expected.parse::<Trial>(), Ok(trial));
    }

    #[rstest]
    #[case("")]
    #[case("pending")]
    #[case("pending x.y.z")]
    #[case("started 0.1.1")]
    #[case("started 0.1.1 hier")]
    #[case("launched 0.1.1")]
    #[case("pending 0.1.1 de trop")]
    fn un_etat_illisible_est_refuse(#[case] text: &str) {
        assert_eq!(text.parse::<Trial>(), Err(BadTrial(text.to_string())));
    }

    const OLD: bool = true;
    const NO_OLD: bool = false;
    const LATER: u64 = T + STARTUP_GRACE_SECS + 1;

    #[rstest]
    #[case::rien(None, v(0, 1, 1), OLD, LATER, LaunchStep::Nothing)]
    #[case::premier_lancement(Some(Trial::Pending(v(0, 1, 1))), v(0, 1, 1), OLD, T, LaunchStep::MarkStarted(v(0, 1, 1)))]
    #[case::pending_d_une_autre(Some(Trial::Pending(v(0, 1, 1))), v(0, 1, 0), OLD, T, LaunchStep::Nothing)]
    #[case::plantage(Some(Trial::Started(v(0, 1, 1), T)), v(0, 1, 1), OLD, LATER, LaunchStep::RollBack(v(0, 1, 1)))]
    #[case::autre_fenetre_qui_demarre(Some(Trial::Started(v(0, 1, 1), T)), v(0, 1, 1), OLD, T + 5, LaunchStep::Nothing)]
    #[case::horloge_qui_recule(Some(Trial::Started(v(0, 1, 1), T)), v(0, 1, 1), OLD, T - 100, LaunchStep::RollBack(v(0, 1, 1)))]
    #[case::plantage_sans_old(Some(Trial::Started(v(0, 1, 1), T)), v(0, 1, 1), NO_OLD, LATER, LaunchStep::Forget)]
    #[case::started_d_une_plus_recente(Some(Trial::Started(v(0, 1, 2), T)), v(0, 1, 1), OLD, LATER, LaunchStep::Nothing)]
    #[case::started_d_une_plus_ancienne(Some(Trial::Started(v(0, 1, 1), T)), v(0, 1, 2), OLD, LATER, LaunchStep::Forget)]
    #[case::apres_retour(Some(Trial::RolledBack(v(0, 1, 1))), v(0, 1, 0), NO_OLD, LATER, LaunchStep::Nothing)]
    #[case::reinstallee_a_la_main(Some(Trial::RolledBack(v(0, 1, 1))), v(0, 1, 1), NO_OLD, LATER, LaunchStep::Forget)]
    #[case::plus_recente(Some(Trial::RolledBack(v(0, 1, 1))), v(0, 1, 2), NO_OLD, LATER, LaunchStep::Forget)]
    fn ce_que_fait_un_lancement(
        #[case] trial: Option<Trial>,
        #[case] current: Version,
        #[case] old_exists: bool,
        #[case] now: u64,
        #[case] expected: LaunchStep,
    ) {
        assert_eq!(on_launch(trial, current, old_exists, now), expected);
    }

    #[rstest]
    #[case::rien(None, v(0, 1, 1), true)]
    #[case::deja_installee_par_une_autre_fenetre(Some(Trial::Pending(v(0, 1, 1))), v(0, 1, 1), false)]
    #[case::une_plus_recente_attend(Some(Trial::Pending(v(0, 1, 2))), v(0, 1, 1), false)]
    #[case::en_essai(Some(Trial::Started(v(0, 1, 1), T)), v(0, 1, 1), false)]
    #[case::une_plus_ancienne_attendait(Some(Trial::Pending(v(0, 1, 1))), v(0, 1, 2), true)]
    #[case::apres_retour(Some(Trial::RolledBack(v(0, 1, 1))), v(0, 1, 2), true)]
    fn remplacer_l_exe_seulement_si_personne_ne_l_a_fait(
        #[case] trial: Option<Trial>,
        #[case] release: Version,
        #[case] expected: bool,
    ) {
        assert_eq!(may_replace(trial, release), expected);
    }

    #[rstest]
    #[case(Some(Trial::Started(v(0, 1, 1), T)), v(0, 1, 1), true)]
    #[case(Some(Trial::Started(v(0, 1, 1), T)), v(0, 1, 0), false)]
    #[case(Some(Trial::RolledBack(v(0, 1, 1))), v(0, 1, 0), false)]
    #[case(Some(Trial::Pending(v(0, 1, 1))), v(0, 1, 1), false)]
    #[case(None, v(0, 1, 1), false)]
    fn la_premiere_image_valide_l_essai(
        #[case] trial: Option<Trial>,
        #[case] current: Version,
        #[case] expected: bool,
    ) {
        assert_eq!(first_frame_ends_trial(trial, current), expected);
    }

    #[rstest]
    #[case::sans_etat(UpdatePolicy::Automatic, None, v(0, 1, 0), UpdatePolicy::Automatic)]
    #[case::apres_retour(UpdatePolicy::Automatic, Some(Trial::RolledBack(v(0, 1, 1))), v(0, 1, 0), UpdatePolicy::NotifyOnly)]
    #[case::off_reste_off(UpdatePolicy::Off, Some(Trial::RolledBack(v(0, 1, 1))), v(0, 1, 0), UpdatePolicy::Off)]
    #[case::notify_reste(UpdatePolicy::NotifyOnly, Some(Trial::RolledBack(v(0, 1, 1))), v(0, 1, 0), UpdatePolicy::NotifyOnly)]
    #[case::deja_plus_recente(UpdatePolicy::Automatic, Some(Trial::RolledBack(v(0, 1, 1))), v(0, 1, 1), UpdatePolicy::Automatic)]
    #[case::essai_en_cours(UpdatePolicy::Automatic, Some(Trial::Started(v(0, 1, 1), T)), v(0, 1, 1), UpdatePolicy::Automatic)]
    fn la_politique_apres_un_retour(
        #[case] configured: UpdatePolicy,
        #[case] trial: Option<Trial>,
        #[case] current: Version,
        #[case] expected: UpdatePolicy,
    ) {
        assert_eq!(effective_policy(configured, trial, current), expected);
    }
```

`RUSTC_WRAPPER= rtk cargo test -p domain update` : rouge (types absents).

- [ ] **Étape 2 : code** (std seulement) :

```rust
/// Le temps qu'un lancement a pour présenter sa première image avant
/// qu'un autre lancement de la même version le croie planté.
pub const STARTUP_GRACE_SECS: u64 = 20;

/// Où en est une version installée par remplacement de l'exécutable
/// (une ligne du fichier `<exe>.update-state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trial {
    /// Installée, pas encore lancée.
    Pending(Version),
    /// Lancée à cette heure (secondes Unix), première image pas encore présentée.
    Started(Version, u64),
    /// A planté avant sa première image : l'ancienne version a été remise.
    RolledBack(Version),
}

/// Une ligne d'état illisible (on l'oublie, en le journalisant).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("état de mise à jour illisible : « {0} »")]
pub struct BadTrial(pub String);

/// Ce que le lancement doit faire de l'état, avant d'ouvrir la fenêtre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchStep {
    Nothing,
    /// Écrire `Started(v, maintenant)`.
    MarkStarted(Version),
    /// Remettre `.old`, écrire `RolledBack(v)`, relancer.
    RollBack(Version),
    /// L'état ne concerne plus aucune version à venir : l'effacer.
    Forget,
}

pub fn on_launch(trial: Option<Trial>, current: Version, old_exists: bool, now: u64) -> LaunchStep {
    match trial {
        None => LaunchStep::Nothing,
        Some(Trial::Pending(v)) if v == current => LaunchStep::MarkStarted(v),
        Some(Trial::Started(v, at)) if v == current => {
            let starting = at <= now && now - at <= STARTUP_GRACE_SECS;
            match (starting, old_exists) {
                (true, _) => LaunchStep::Nothing,
                (false, true) => LaunchStep::RollBack(v),
                (false, false) => LaunchStep::Forget,
            }
        }
        // Une version plus récente attend ou s'essaie (autre fenêtre encore
        // ancienne) : ne pas y toucher.
        Some(Trial::Pending(v) | Trial::Started(v, _)) if current < v => LaunchStep::Nothing,
        Some(Trial::RolledBack(bad)) if current < bad => LaunchStep::Nothing,
        Some(_) => LaunchStep::Forget,
    }
}

/// Le fil peut-il remplacer l'exécutable par `release` ? Non si une autre
/// fenêtre l'a déjà fait pour cette version ou une plus récente.
pub fn may_replace(trial: Option<Trial>, release: Version) -> bool {
    match trial {
        Some(Trial::Pending(v) | Trial::Started(v, _)) => v < release,
        _ => true,
    }
}

pub fn first_frame_ends_trial(trial: Option<Trial>, current: Version) -> bool {
    matches!(trial, Some(Trial::Started(v, _)) if v == current)
}

pub fn effective_policy(configured: UpdatePolicy, trial: Option<Trial>, current: Version) -> UpdatePolicy {
    match (configured, trial) {
        (UpdatePolicy::Automatic, Some(Trial::RolledBack(bad))) if current < bad => {
            UpdatePolicy::NotifyOnly
        }
        _ => configured,
    }
}
```

Plus `Display` et `FromStr` de `Trial` : mot-clé, espace, `Version`, et l'heure pour `started` ; rien après. Vert. La couverture du domaine reste au-dessus de 90 % (`cargo llvm-cov -p domain --fail-under-lines 90`, job `coverage` de la CI).

- [ ] **Étape 3 : portes, commit** `feat(domain): essai d'une nouvelle version, retour, plusieurs instances, politique forcée`.

---

### Tâche 5 : manifeste signé (infrastructure), clé bouche-trou et clé d'essai

**Fichiers :**
- Modifier : `Cargo.toml` (workspace : `ureq = { version = "3", features = ["platform-verifier"] }`, `sha2 = "0.10"`, `aws-lc-rs = "1"`, `self-replace = "1.5"`, `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`), avec les commentaires de dictatingUnicorns (système de certificats pour les proxys d'entreprise ; aws-lc-rs déjà lié par rustls)
- Modifier : `crates/infrastructure/Cargo.toml` (ces crates, et `tempfile` en dépendance normale)
- Créer : `crates/infrastructure/src/update/mod.rs` (vide pour l'instant, sauf `pub mod manifest;`), `crates/infrastructure/src/update/manifest.rs` (repris de dictatingUnicorns `manifest.rs`), `crates/infrastructure/update-signing-key.pub` (bouche-trou), `crates/infrastructure/tests/fixtures/test-signing-key.pem`, `crates/infrastructure/tests/fixtures/test-signing-key.pub`, `crates/infrastructure/tests/fixtures/signed-latest.json`
- Modifier : `crates/infrastructure/src/lib.rs` (`pub mod update;`)

- [ ] **Étape 1 : versions.** Vérifier les dernières versions compatibles et ce que le lock choisit (`RUSTC_WRAPPER= cargo update --dry-run -p …` après ajout, ou `cargo search ureq --limit 1`…). Si une **majeure** a changé par rapport à dictatingUnicorns (autre que `sha2` 0.11, déjà connue : on reste en 0.10), s'arrêter et demander (CLAUDE.md).

- [ ] **Étape 2 : la clé bouche-trou.** `crates/infrastructure/update-signing-key.pub` contient exactement :

```
CLE-PUBLIQUE-A-FOURNIR
```

La vraie clé (64 caractères hexadécimaux, tâche 13) prendra sa place, **dans ce fichier et nulle part ailleurs**.

- [ ] **Étape 3 : la clé d'essai** (jetable, versionnée, **jamais** utilisée pour une release). C'est la graine `[7; 32]` des tests de dictatingUnicorns, écrite en PEM :

```bash
cd /c/Users/alexa/dev/perso/tools/shellingUnicorns/crates/infrastructure/tests/fixtures
printf '302e020100300506032b657004220420%s' "$(printf '07%.0s' $(seq 32))" | xxd -r -p > /tmp/k.der
openssl pkey -inform DER -in /tmp/k.der -out test-signing-key.pem && rm /tmp/k.der
openssl pkey -in test-signing-key.pem -pubout -outform DER | tail -c 32 | xxd -p -c 32 > test-signing-key.pub
cat test-signing-key.pub   # ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c
```

(Vérifié le 24/12/2026 avec OpenSSL 3.5.5 de Git Bash : la clé publique attendue est celle ci-dessus. Remplacer `/tmp` par le scratchpad si besoin.) En tête de `test-signing-key.pem`, impossible de commenter : la dire jetable dans `tests/fixtures/README.md` (deux lignes).

- [ ] **Étape 4 : tests (rouges)** — porter `manifest.rs` de dictatingUnicorns avec ces changements :
  - `asset_name` : `shellingUnicorns-setup.msi`, `shellingUnicorns-windows-x64.exe`, `shellingUnicorns-linux-x64`, `shellingUnicorns-macos-arm64` (les cibles de dictatingUnicorns ; macOS x64 : question 4) ;
  - `pub const PLACEHOLDER_KEY: &str = "CLE-PUBLIQUE-A-FOURNIR";` et `pub fn has_release_key() -> bool` (vrai si `UPDATE_PUBLIC_KEY` décode en 32 octets) ;
  - les tests en français ; le test de la clé intégrée et celui de la fixture remplacés par :

```rust
    /// La clé publique d'essai (fixtures/test-signing-key.pem) : jamais la clé de release.
    const FIXTURE_PUBLIC_KEY: &str = include_str!("../../tests/fixtures/test-signing-key.pub");

    #[test]
    fn la_cle_d_essai_des_tests_est_celle_de_la_graine_7() {
        assert_eq!(FIXTURE_PUBLIC_KEY.trim(), test_public_key_hex());
    }

    #[test]
    fn la_cle_integree_est_le_bouche_trou_ou_32_octets() {
        let key = UPDATE_PUBLIC_KEY.trim();
        assert!(
            key == PLACEHOLDER_KEY || decode_hex(key).is_some_and(|k| k.len() == 32),
            "update-signing-key.pub : ni le bouche-trou ni 64 caractères hexadécimaux"
        );
        assert_eq!(has_release_key(), key != PLACEHOLDER_KEY);
    }

    #[test]
    fn avec_le_bouche_trou_tout_manifeste_est_refuse() {
        let signed = sign_json(&manifest_json("0.2.0"));
        assert_eq!(
            select(&signed, PLACEHOLDER_KEY, v010(), InstallKind::Msi),
            Err(refused("signature illisible"))
        );
    }

    /// Signé par scripts/sign-manifest.py avec la clé d'essai : le script et
    /// l'app s'accordent sur la charge signée.
    #[test]
    fn un_manifeste_signe_par_le_script_de_release_se_verifie() {
        let text = include_str!("../../tests/fixtures/signed-latest.json");
        let m: Manifest = serde_json::from_str(text).expect("manifeste");
        assert_eq!(verify(&m, FIXTURE_PUBLIC_KEY), Ok(()));
    }

    #[test]
    fn chaque_cible_publiee_a_son_fichier() {
        // Chaque cible construite par release.yml a son fichier (sinon : pas de mise à jour).
        if cfg!(any(
            all(windows, target_arch = "x86_64"),
            all(target_os = "linux", target_arch = "x86_64"),
            all(target_os = "macos", target_arch = "aarch64")
        )) {
            assert!(asset_name(InstallKind::ReplaceBinary).is_some());
        }
    }
```

  Les autres tests de dictatingUnicorns sont repris tels quels, traduits et renommés en shellingUnicorns : plus récente signée → le MSI ; copie portable → son binaire ; plus ancienne ou égale → `None` ; non signé → refusé ; modifié → « signature fausse » ; autre clé → « signature fausse » ; sans le fichier → refusé ; charge identique au script. Le `manifest_json` des tests liste les quatre assets.

- [ ] **Étape 5 : la fixture.** Écrire `signed-latest.json` sans signature (même contenu que celui de dictatingUnicorns : version `0.1.1`, notes `Essai é`, un asset `a`), puis le signer **avec la clé d'essai** par le script de la tâche 11. En attendant, prendre celui de dictatingUnicorns, dont seul le nom change :

```bash
cd /c/Users/alexa/dev/perso/tools/shellingUnicorns
F=crates/infrastructure/tests/fixtures
UPDATE_SIGNING_KEY="$(cat $F/test-signing-key.pem)" \
  python ../dictatingUnicorns/scripts/sign-manifest.py $F/signed-latest.json $F/test-signing-key.pub
```

- [ ] **Étape 6 : code**, puis vert : `RUSTC_WRAPPER= rtk cargo test -p infrastructure update::manifest`.

- [ ] **Étape 7 : portes, commit** `feat(infrastructure): manifeste des mises à jour signé (Ed25519), clé bouche-trou`.

---

### Tâche 6 : installation, état de l'essai, adaptateur `PagesUpdates` (infrastructure)

**Fichiers :**
- Créer : `crates/infrastructure/src/update/install.rs` (repris de dictatingUnicorns `install.rs`), `crates/infrastructure/src/update/state.rs` (neuf)
- Modifier : `crates/infrastructure/src/update/mod.rs` (repris de dictatingUnicorns `mod.rs`)

**Changements par rapport à dictatingUnicorns :**
- `STAGING_PREFIX = "shellingUnicorns-update"` ; `MANIFEST_URL = "https://ajustor.github.io/shellingUnicorns/latest.json"` ; `pub const SITE_URL: &str = "https://ajustor.github.io/shellingUnicorns/"` ; variable de remplacement `SHELLING_UNICORNS_UPDATE_URL` (la signature est vérifiée quand même) ; User-Agent `shellingUnicorns/<version>`. `MAX_ASSET_BYTES` reste à 256 Mio.
- `PagesUpdates` implémente **le port de shellingUnicorns**. `download(&Release) -> Result<Downloaded, _>` garde les octets vérifiés dans `self.downloaded` et rend `Downloaded::new(release.clone())`. `install(Downloaded)` refuse un jeton dont la version n'est pas celle téléchargée (`UpdateError::Install`).
- `PagesUpdates::new(current, exe: PathBuf, pending, state: Option<UpdateState>)` : `exe` est le chemin capturé **une fois** au lancement (voir les écarts : `current_exe()` après remplacement), et `old_path`, l'état et le verrou en dérivent.
- `replace_binary(bytes, exe: &Path)` copie d'abord `exe` vers `old_path(exe)` (`std::fs::copy`, permissions comprises sous Unix), puis appelle `self_replace`. `pub fn old_path(exe: &Path) -> PathBuf` ajoute `.old` au nom complet (`shelling-unicorns.exe` → `shelling-unicorns.exe.old`), de même `state_path` (`.update-state`) et `lock_path` (`.update-lock`).
- **Plusieurs instances** : en `ReplaceBinary`, `install` prend le verrou `lock_path(exe)` par création exclusive (`OpenOptions::new().write(true).create_new(true)`). Sous le verrou, il relit l'état : si `!may_replace(state.read(), version)`, il rend `Applied::NextLaunch` **sans rien remplacer** (une autre fenêtre l'a fait) ; sinon il copie `.old`, remplace et écrit `Trial::Pending(version)`. Le verrou est rendu dans tous les cas (garde qui l'efface à la sortie de portée). Verrou déjà pris : `UpdateError::Install("une autre fenêtre installe déjà")`, journalisé et réessayé le lendemain. Un verrou de plus d'une heure (plantage pendant l'installation) est périmé et repris (`fn lock_is_stale(age_secs: u64) -> bool`, testée).
- `pub fn restore_previous(old: &Path) -> Result<(), UpdateError>` : `self_replace(old)` puis suppression de `old`. Ne sert qu'au retour, à la tâche 8.
- Script du MSI : `msi_script(msi, exe: &Path, version: &str, relaunch: bool)`. Par rapport à `msi_relaunch_script` de dictatingUnicorns :
  1. il **attend que toutes les fenêtres soient fermées** : `while (Get-Process -Name 'shelling-unicorns' -ErrorAction SilentlyContinue) { Start-Sleep -Seconds 2 }`. Sinon `msiexec /passive` remplacerait un exe ouvert ailleurs, et le Restart Manager pourrait fermer les autres fenêtres et leurs shells. Le script tourne après la sortie de ce processus, donc il n'attend que les autres ;
  2. il **ne réinstalle pas** si une autre fenêtre l'a déjà fait : `if ((Get-Item $exe).VersionInfo.ProductVersion -eq '<version>') { … pas de msiexec … }`. `winresource` écrit la version du paquet dans la ressource de l'exe (à vérifier à la tâche 9) ;
  3. il ne relance `exe` (après un code 0 ou 3010) que si `relaunch`.
  
  `PendingMsi::run_on_quit(relaunch: bool)`.
- Une écriture ratée de l'état après un remplacement réussi est journalisée, pas remontée : la mise à jour est faite.
- `state.rs` : `UpdateState { path }`, `UpdateState::for_exe(exe)` (fichier `<exe>.update-state`, à côté de l'exécutable : propre à chaque copie, jamais dans `%APPDATA%`), `read() -> Option<Trial>` (absent ou illisible → `None`, illisible journalisé), `write(Trial)` (écriture dans un fichier temporaire du même dossier puis renommage), `clear()`. Une installation MSI (Program Files, non inscriptible) n'en écrit jamais : `pending` n'est écrit qu'en `ReplaceBinary`.

- [ ] **Étape 1 : tests (rouges)** — ceux de dictatingUnicorns (`kind_for_location`, `verify_digest`, `stage_msi`, guillemets du script, base64), traduits et renommés en shellingUnicorns, plus :

```rust
    // install.rs
    #[test]
    fn l_ancien_binaire_garde_son_nom_complet() {
        assert_eq!(
            old_path(Path::new(r"C:\outils\shelling-unicorns.exe")),
            PathBuf::from(r"C:\outils\shelling-unicorns.exe.old")
        );
        assert_eq!(
            old_path(Path::new("/home/a/.local/bin/shelling-unicorns")),
            PathBuf::from("/home/a/.local/bin/shelling-unicorns.old")
        );
    }

    const EXE: &str = r"C:\Program Files\shellingUnicorns\shelling-unicorns.exe";

    #[test]
    fn le_script_attend_les_autres_fenetres_et_ne_reinstalle_pas() {
        let script = msi_script(Path::new(r"C:\Temp\a.msi"), Path::new(EXE), "0.1.1", false);
        assert!(script.contains("Get-Process -Name 'shelling-unicorns'"), "{script}");
        assert!(script.contains("VersionInfo.ProductVersion -eq '0.1.1'"), "{script}");
        assert!(script.contains("/passive"), "{script}");
    }

    #[test]
    fn sans_relance_le_script_ne_rouvre_rien() {
        let script = msi_script(Path::new(r"C:\Temp\a.msi"), Path::new(EXE), "0.1.1", false);
        assert!(!script.contains("Start-Process -FilePath 'C:"), "{script}");
    }

    #[test]
    fn avec_relance_le_script_relance_apres_succes() {
        let script = msi_script(Path::new(r"C:\Temp\a.msi"), Path::new(EXE), "0.1.1", true);
        assert!(script.contains("-eq 0 -or $p.ExitCode -eq 3010"), "{script}");
        assert!(script.contains(&format!("'{EXE}'")), "{script}");
    }

    #[rstest]
    #[case(0, false)]
    #[case(3_600, false)]
    #[case(3_601, true)]
    fn un_verrou_d_une_heure_est_perime(#[case] age: u64, #[case] expected: bool) {
        assert_eq!(lock_is_stale(age), expected);
    }

    #[test]
    fn l_etat_et_le_verrou_sont_a_cote_de_l_exe() {
        let exe = Path::new("/opt/su/shelling-unicorns");
        assert_eq!(state_path(exe), PathBuf::from("/opt/su/shelling-unicorns.update-state"));
        assert_eq!(lock_path(exe), PathBuf::from("/opt/su/shelling-unicorns.update-lock"));
    }

    // state.rs
    #[test]
    fn l_etat_s_ecrit_se_relit_et_s_efface() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = dir.path().join("shelling-unicorns.exe");
        let state = UpdateState::for_exe(&exe);
        assert_eq!(state.read(), None);
        let v011 = Version { major: 0, minor: 1, patch: 1 };
        state.write(Trial::Pending(v011)).expect("écrit");
        assert_eq!(state.read(), Some(Trial::Pending(v011)));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("shelling-unicorns.exe.update-state")).expect("lu"),
            "pending 0.1.1\n"
        );
        state.clear();
        assert_eq!(state.read(), None);
    }

    #[test]
    fn un_etat_illisible_compte_comme_aucun() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = dir.path().join("shelling-unicorns");
        std::fs::write(state_path(&exe), "n'importe quoi").expect("écrit");
        assert_eq!(UpdateState::for_exe(&exe).read(), None);
    }
```

- [ ] **Étape 2 : code**, puis vert. Aucun test n'appelle `latest`, `download`, `replace_binary` ni `restore_previous` (réseau, exécutable de test).

- [ ] **Étape 3 :** `RUSTC_WRAPPER= rtk cargo test -p infrastructure update` puis les portes. `check-architecture.sh` passe sans changement : l'infrastructure peut tout prendre, sauf egui, wgpu, winit et la présentation.

- [ ] **Étape 4 : commit** `feat(infrastructure): PagesUpdates, .old, état de l'essai, MSI à la fermeture`.

---

### Tâche 7 : pastille, « Redémarrer maintenant », politique rechargée (présentation)

**Fichiers :**
- Créer : `crates/presentation/src/update_news.rs` (repris de dictatingUnicorns `update_news.rs`, textes et actions propres au terminal)
- Modifier : `crates/presentation/src/lib.rs` (`pub mod update_news;`, `Services::updates: Option<UpdateLink>`, `Services::on_first_frame`, `Services::start_dir` (tâche 3), `run` rend `Exit`)
- Modifier : `crates/presentation/src/chrome.rs` (pastille dans la barre de titre, `ChromeOutput::update_clicked`)
- Modifier : `crates/presentation/src/settings.rs` (`Effect::Updates`)
- Modifier : `crates/presentation/src/window.rs` (réception des nouvelles, dialogue de confirmation, sortie `Exit::Restart`, appel unique de `on_first_frame`)
- Modifier : `crates/application/src/ports.rs` et `fakes.rs` (`Opener::open_url`), `crates/infrastructure/src/opener.rs`

**Liens avec l'app (sans nouvelle crate dans `presentation`) :**

```rust
/// Le lien avec le fil des mises à jour (créé par l'app).
pub struct UpdateLink {
    /// Les nouvelles du fil.
    pub news: std::sync::mpsc::Receiver<update_news::UpdateNews>,
    /// Rempli par la fenêtre dès que la boucle existe : réveille la boucle
    /// (un `UserEvent` par le proxy) quand une nouvelle arrive.
    pub waker: std::sync::Arc<std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>>,
    /// La politique relue dans config.toml (effet `Updates`).
    pub set_policy: Box<dyn Fn(domain::update::UpdatePolicy) + Send>,
    /// La page du site (nouvelle version seulement annoncée).
    pub site_url: String,
}

/// Comment la fenêtre s'est fermée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Closed,
    /// « Redémarrer maintenant » confirmé : l'app relance la nouvelle version.
    Restart,
}
```

`Services::on_first_frame: Option<Box<dyn FnOnce() + Send>>` est appelé une fois, au jalon `FirstFrame` de `timing.rs`.

**Pastille :** à droite du titre, dans la barre de titre, un petit bouton discret (texte faible, fond `p.panel`, arrondi 4) avec `UpdateNews::label()`. L'info-bulle donne `text()`. Elle ne s'affiche que s'il y a une nouvelle. Le clic dépend de `action()` :
- `OpenSite` → `opener.open_url(site_url)` ;
- `Restart` → `restart_flow(live)` : si `restart_needs_confirmation(live)` (domaine), le dialogue s'ouvre ; sinon `Exit::Restart` tout de suite. `live` = 1 si le panneau est `Running` ou `Opening`, sinon 0.

Le dialogue utilise `unicorns_ui::dialog::Dialog` + `buttons`, pas `confirm` qui écrit « Cancel » en anglais. Titre « Redémarrer maintenant ? » ; texte « La version {v} est prête. Redémarrer arrête les programmes en cours dans ce terminal. » ; pour `OnQuit` (MSI), une phrase de plus : « L'installation attendra que toutes les fenêtres de shellingUnicorns soient fermées. » ; boutons `kit::danger_button("Redémarrer")` et « Annuler ». Échap annule.

- [ ] **Étape 1 : tests (rouges)**, `update_news.rs` :

```rust
    const V: Version = Version { major: 0, minor: 1, patch: 1 };

    #[rstest]
    #[case(UpdateNews::Available(V), "v0.1.1 disponible")]
    #[case(UpdateNews::NextLaunch(V), "v0.1.1 prête")]
    #[case(UpdateNews::OnQuit(V), "v0.1.1 prête")]
    fn l_etiquette_de_la_pastille(#[case] news: UpdateNews, #[case] expected: &str) {
        assert_eq!(news.label(), expected);
    }

    #[rstest]
    #[case(
        UpdateNews::Available(V),
        "La version 0.1.1 est sortie : cliquer pour ouvrir le site."
    )]
    #[case(
        UpdateNews::NextLaunch(V),
        "Version 0.1.1 installée : elle sera là au prochain lancement. Cliquer pour redémarrer maintenant."
    )]
    #[case(
        UpdateNews::OnQuit(V),
        "Version 0.1.1 prête : elle s'installera à la fermeture. Cliquer pour l'installer et redémarrer maintenant."
    )]
    fn chaque_nouvelle_dit_ce_qui_l_attend(#[case] news: UpdateNews, #[case] expected: &str) {
        assert_eq!(news.text(), expected);
    }

    #[rstest]
    #[case(UpdateNews::Available(V), BadgeAction::OpenSite)]
    #[case(UpdateNews::NextLaunch(V), BadgeAction::Restart)]
    #[case(UpdateNews::OnQuit(V), BadgeAction::Restart)]
    fn le_clic_de_la_pastille(#[case] news: UpdateNews, #[case] expected: BadgeAction) {
        assert_eq!(news.action(), expected);
    }

    #[rstest]
    #[case(0, RestartFlow::Now)]
    #[case(1, RestartFlow::Ask)]
    fn redemarrer_avec_un_shell_en_cours_demande(#[case] live: usize, #[case] expected: RestartFlow) {
        assert_eq!(restart_flow(live), expected);
    }
```

`settings.rs` : ajouter au tableau `rstest` des effets `#[case::mises_a_jour(Config { updates: UpdatePolicy::Off, ..base() }, vec![Effect::Updates])]`.

`chrome.rs` : avec une nouvelle, la barre garde sa hauteur et la zone de la grille ne change pas (comme `frame_with_config`, un test qui dessine une image egui sans GPU et compare `grid`).

`opener.rs` (infrastructure) : `open_url_command(Platform::Windows, "https://a/b")` → `explorer.exe` avec l'URL **telle quelle** (pas de `/` changé en `\`) ; `open` / `xdg-open` ailleurs.

- [ ] **Étape 2 : code**, puis vert. Dans `window.rs` :
  - au `resumed`, remplir `link.waker` avec un réveil par le proxy (`UserEvent::Update`) ;
  - à chaque `UserEvent::Update` et à chaque image, vider `news.try_recv()` et garder la dernière nouvelle ;
  - effet `Updates` → `(link.set_policy)(new.updates)` ;
  - `restart: bool` dans `App`, mis à vrai au « Redémarrer » confirmé, suivi d'un `event_loop.exit()`. Ne pas toucher aux cinq autres sorties. `run` rend `Exit::Restart` si `restart`, sinon `Exit::Closed`.

- [ ] **Étape 3 : portes, commit** `feat(presentation): pastille de mise à jour, Redémarrer maintenant avec confirmation`.

---

### Tâche 8 : fil des mises à jour, garde du lancement, fermeture (app)

**Fichiers :**
- Créer : `crates/app/src/updates.rs` (repris de dictatingUnicorns `crates/app/src/updates.rs`)
- Modifier : `crates/app/src/main.rs`

**Le fil** (`updates::start(config_policy, exe, state, current) -> (UpdateControl, UpdateLink)`) :
- `UpdateControl { policy: Arc<Mutex<UpdatePolicy>>, pending: PendingMsi }`. `set_policy` (le `UpdateLink::set_policy`) range `effective_policy(nouvelle, state.read(), current)` (domaine).
- Pas de `idle` ni de `wait` : `CheckForUpdate { updates, policy, current }` de shellingUnicorns.
- `FIRST_CHECK_DELAY = 20 s`, `NAP = 60 s`, `last` noté à chaque tour comme dans dictatingUnicorns (question 6).
- Les issues comme dans dictatingUnicorns : `Available` → `UpdateNews::Available` (le fil continue, pour annoncer une version plus récente le lendemain) ; `Installed(_, NextLaunch | OnQuit)` → la nouvelle, puis le fil s'arrête ; erreur → `log::warn!`, nouvel essai le lendemain.
- Après chaque nouvelle envoyée (`std::sync::mpsc::Sender`), appeler le réveil s'il est déjà rempli (`waker.get()`).
- Si `!manifest::has_release_key()` (bouche-trou) : `log::warn!("mises à jour : pas de clé publique dans ce binaire, aucune mise à jour possible")` et **pas de fil** (aucune requête).

**La garde du lancement** (dans `main`, après la lecture de la configuration, avant `presentation::run`) :
- `exe = current_exe()` **une seule fois**, tout au début de `main`, puis passé partout : garde, fil (`PagesUpdates`), `on_first_frame`, relance. Sans `exe` (erreur), pas de garde et pas de fil.
- `state = UpdateState::for_exe(&exe)` (à côté de l'exe, propre à cette copie), `old = install::old_path(&exe)`, `trial = state.read()`.
- `on_launch(trial, current, old.is_file(), maintenant)` :
  - `Nothing` : rien ;
  - `MarkStarted(v)` : `state.write(Started(v, maintenant))` ;
  - `Forget` : `state.clear()` ;
  - `RollBack(v)` : `log::error!("la version {v} a planté avant sa première image : retour à la précédente")`, puis `install::restore_previous(&old)`, `state.write(RolledBack(v))` et relance de `exe` avec les mêmes arguments (`std::env::args_os().skip(1)`, processus détaché). Code 0. Si le retour échoue : journaliser, effacer l'état, continuer le lancement.
- `on_first_frame` (vers `Services`) : si `first_frame_ends_trial(state.read(), current)`, effacer l'état et supprimer `old` (erreur journalisée).

**La fin** (après `presentation::run`, une seule fois, quelle que soit la sortie de la boucle) :
- `Exit::Closed` → `control.pending.run_on_quit(false)` (le MSI s'installe, rien ne se relance) ;
- `Exit::Restart` → MSI en attente : `run_on_quit(true)` ; sinon relancer `exe` avec les mêmes arguments. L'exécutable remplacé est déjà au même chemin.

Les arguments relancés sont ceux d'origine : `-e` et `-d` sont gardés. Le dossier courant du terminal relancé est celui du processus, pas celui où le shell s'était déplacé ; à noter dans les notes du jalon.

- [ ] **Étape 1 :** test de ce qui est pur dans `updates.rs`, l'issue convertie en nouvelle (`fn news_of(outcome) -> Option<UpdateNews>`, table `rstest` sur les quatre issues et une erreur). Rouge puis vert. Le reste est du câblage : ni réseau ni remplacement dans les tests.

- [ ] **Étape 2 : code** de `main.rs` et `updates.rs`.

- [ ] **Étape 3 : essai sans réseau ni remplacement**, en release. `SHELLING_UNICORNS_CONFIG_DIR` pointe vers un dossier du scratchpad, `SHELLING_UNICORNS_UPDATE_URL=http://127.0.0.1:9/latest.json` (port fermé), `RUST_LOG=info`. Le binaire porte encore la clé bouche-trou : le journal doit dire « pas de clé publique… » et aucun fil ne démarre. Puis, avec un **binaire copié dans le scratchpad**, jamais `target/release` lui-même :
  1. écrire `started 0.1.0 1` dans `<copie>.update-state` **sans** `.old` à côté de la copie, lancer la copie : l'état est effacé (`Forget`), la fenêtre s'ouvre ;
  2. écrire `pending 0.1.0`, lancer : après la première image, plus d'état ;
  3. écrire `rolled-back 0.2.0`, lancer : l'état reste ;
  4. écrire `started 0.1.0 <maintenant>` (heure Unix du moment, `date +%s`) avec un `.old` à côté, lancer aussitôt : rien n'est remis (une autre fenêtre démarre, moins de 20 s), et l'état est effacé après la première image. Puis supprimer le `.old`.
  
  Arrêter chaque PID lancé. Le vrai retour (`RollBack`) remplace un exécutable : il est laissé à la procédure de l'utilisateur (tâche 15).

- [ ] **Étape 4 : portes, commit** `feat(app): fil des mises à jour, retour au .old, MSI à la fermeture, redémarrage demandé`.

---

### Tâche 9 : icône (script, ressources, exe, fenêtre)

**Fichiers :**
- Créer : `scripts/make_icon.py` (repris de dictatingUnicorns `make_icon.py`), `assets/icon.png`, `assets/icon.ico`, `assets/icon-64.rgba`
- Créer : `crates/app/build.rs` (repris de dictatingUnicorns `crates/app/build.rs`)
- Modifier : `crates/app/Cargo.toml` (`[build-dependencies] winresource = "0.1"`), `crates/presentation/src/window.rs` (icône de fenêtre), `crates/presentation/src/chrome.rs` (`TitleBar::icon`)

- [ ] **Étape 1 : le script.** Reprendre de dictatingUnicorns les étapes 1 (fond par ligne), 2 (effacer le globe sans le sabot) et 4 (sabot devant, coins transparents), à l'identique : elles sont calées sur `../browsingUnicorns/assets/icon.png`. Remplacer l'étape 3 (le micro) par **une fenêtre de terminal avec l'invite `>_`**, dans le même style néon et à la même place (centre ≈ (195, 205), dessin ×4 puis réduit) :
  - lueur cyan floutée (`GaussianBlur(6*S)`, `(60, 200, 240, 110)`) autour d'un rectangle arrondi d'environ 64 × 50 px ;
  - corps `BODY` (38, 92, 170), contour `CYAN` (90, 225, 245) de 3 px ;
  - bandeau de titre `DARK` (22, 40, 88) en haut, avec trois points cyan ;
  - dans le corps, le chevron `>` (deux segments cyan de 4 px, bouts arrondis) puis le soulignement `_` (rectangle cyan arrondi) ;
  - un reflet `BODY_HI` (74, 140, 215) à gauche, comme sur la capsule du micro.
  
  Le script écrit aussi `assets/icon-64.rgba`, l'icône réduite en 64 × 64 et en octets RGBA bruts (16 384 octets), pour la fenêtre, sans décodeur PNG dans `presentation` :

```python
im.resize((64, 64), Image.LANCZOS).tobytes()  # écrit dans sys.argv[5]
```

Usage en tête : `python scripts/make_icon.py ../browsingUnicorns/assets/icon.png assets/icon.png assets/icon.ico preview.png assets/icon-64.rgba` (Pillow requise ; aperçu dans le scratchpad).

- [ ] **Étape 2 :** lancer le script, regarder l'aperçu agrandi (`Read` de l'image), retoucher jusqu'à une icône nette à 16, 32 et 256 px. **Montrer l'aperçu à l'utilisateur dans le rapport du jalon** : c'est un choix visuel.

- [ ] **Étape 3 : l'exe.** `build.rs` comme dans dictatingUnicorns, chemin `../../assets/icon.ico`. Vérifier en release que l'exe a l'icône, en extrayant la ressource avec PowerShell : `[System.Drawing.Icon]::ExtractAssociatedIcon(...)`, enregistrée en PNG dans le scratchpad et regardée.

- [ ] **Étape 4 : la fenêtre.** `const ICON_RGBA: &[u8] = include_bytes!("../../../assets/icon-64.rgba");`. Puis `winit::window::Icon::from_rgba(ICON_RGBA.to_vec(), 64, 64)`, en cas d'erreur un journal et pas d'icône, passé à `WindowAttributes::with_window_icon`. Sous Windows, aussi `with_taskbar_icon` (`WindowAttributesExtWindows`). La même image en `egui::ColorImage::from_rgba_unmultiplied([64, 64], ICON_RGBA)`, chargée une fois, va dans `TitleBar::icon`. Test : `ICON_RGBA.len() == 64 * 64 * 4`.

- [ ] **Étape 5 :** mesurer le démarrage (`scripts/mesure-demarrage.ps1`, 3 essais) : aucun écart notable avec master.

- [ ] **Étape 6 : portes, commit** `feat: icône (licorne à l'invite >_), dans l'exe, la fenêtre et la barre de titre`.

---

### Tâche 10 : MSI avec « Ouvrir shellingUnicorns ici »

**Fichiers :**
- Créer : `scripts/build-msi.ps1` (repris de dictatingUnicorns), `packaging/windows/main.wxs` (repris), `packaging/windows/licence.rtf`
- Modifier : `docs/verifications-v0.1.md` (section Publication, tâche 14)

- [ ] **Étape 1 : runtime Visual C++, comme dictatingUnicorns** (question 5). Le MSI garde les composants du CRT (`msvcp140.dll`, `msvcp140_1.dll`, `vcruntime140.dll`, `vcruntime140_1.dll` depuis `$(var.Crt)`), et `build-msi.ps1` garde la recherche par `vswhere`. Vérifier les DLL que l'exe importe vraiment (`objdump -p target/release/shelling-unicorns.exe | grep "DLL Name"`, ou `dumpbin /dependents` dans l'invite développeur de Visual Studio). Ne livrer que celles qui sont importées, et noter la liste. Si l'utilisateur choisit le CRT statique (question 5), ce sera `.cargo/config.toml` à la place, sans composants CRT ni bloc du runtime dans `install.ps1`.

- [ ] **Étape 2 : `main.wxs`.** Repris de dictatingUnicorns, avec :
  - `Name="shellingUnicorns"`, `Manufacturer="Ajustor"`, `ARPHELPLINK` = `https://ajustor.github.io/shellingUnicorns/` ;
  - **un `UpgradeCode` neuf**, généré par `[guid]::NewGuid()` et jamais celui de dictatingUnicorns : MajorUpgrade désinstallerait l'autre app ;
  - `INSTALLFOLDER` `shellingUnicorns`, fichier `shelling-unicorns.exe` (`Source="$(var.Exe)"`) ;
  - composants CRT de l'étape 1 ;
  - raccourci du menu Démarrer `shellingUnicorns`, description « Terminal rapide et léger » ;
  - interface `WixUI_FeatureTree` (espace de noms `xmlns:ui="http://wixtoolset.org/schemas/v4/wxs/ui"`, `<ui:WixUI Id="WixUI_FeatureTree" />`) et licence MIT en RTF (`<WixVariable Id="WixUILicenseRtf" Value="packaging\windows\licence.rtf" />`). Sans elle, WixUI montre un texte de licence d'exemple ;
  - deux fonctionnalités :

```xml
    <Feature Id="Main" Title="shellingUnicorns" AllowAbsent="no" Display="expand">
      <!-- exe et raccourci, comme dictatingUnicorns -->
      <Feature Id="ContextMenu" Level="1"
               Title="« Ouvrir shellingUnicorns ici » dans l'explorateur"
               Description="Ajoute l'entrée au clic droit sur un dossier et dans le fond d'un dossier.">
        <Component Directory="INSTALLFOLDER" Id="ContextMenuDirectory">
          <RegistryKey Root="HKLM" Key="Software\Classes\Directory\shell\shellingUnicorns">
            <RegistryValue Type="string" Value="Ouvrir shellingUnicorns ici" KeyPath="yes" />
            <RegistryValue Name="Icon" Type="string" Value="[INSTALLFOLDER]shelling-unicorns.exe,0" />
            <RegistryKey Key="command">
              <RegistryValue Type="string"
                             Value="&quot;[INSTALLFOLDER]shelling-unicorns.exe&quot; -d &quot;%V&quot;" />
            </RegistryKey>
          </RegistryKey>
        </Component>
        <Component Directory="INSTALLFOLDER" Id="ContextMenuBackground">
          <RegistryKey Root="HKLM" Key="Software\Classes\Directory\Background\shell\shellingUnicorns">
            <!-- mêmes valeurs -->
          </RegistryKey>
        </Component>
      </Feature>
    </Feature>
```

  Cochée par défaut (`Level="1"`) ; décochable dans l'arbre des fonctionnalités. Vérifier les noms d'attributs WiX 5 (`AllowAbsent`, `Display`) dans la documentation de WiX 5 ou par `wix build` ; corriger si l'outil les refuse. Lors d'une mise à jour `/passive`, MajorUpgrade migre l'état des fonctionnalités (`MigrateFeatures`, vrai par défaut) : le choix de l'utilisateur est gardé. C'est vérifié par l'utilisateur à la tâche 15.

- [ ] **Étape 3 : `build-msi.ps1`.** Repris tel quel (recherche du CRT comprise) : `-Exe` vaut par défaut `target\release\shelling-unicorns.exe`, `-Out` `shellingUnicorns-setup.msi`. Il appelle `wix build -arch x64 -ext WixToolset.UI.wixext -d ProductVersion=$Version -d Exe=$Exe -d Crt=$($crt.FullName) -out $Out packaging\windows\main.wxs`. En tête, les prérequis : `dotnet tool install --global wix --version 5.0.2` puis `wix extension add -g WixToolset.UI.wixext/5.0.2`.

- [ ] **Étape 4 : construction locale du MSI**, si `wix` est déjà installé (`wix --version`). **Ne pas installer d'outil global sans accord** : si `wix` manque, le dire et laisser la construction à `release.yml` (dry run, tâche 15). Le MSI construit n'est **pas installé** ici : c'est à l'utilisateur.

- [ ] **Étape 5 : portes, commit** `feat(packaging): MSI avec « Ouvrir shellingUnicorns ici » (option cochée)`.

---

### Tâche 11 : scripts du site et d'installation

**Fichiers (tous repris de dictatingUnicorns `scripts/`, noms changés) :**
- Créer : `scripts/changelog.py` (tel quel)
- Créer : `scripts/sign-manifest.py`. La charge signée est inchangée. La docstring pointe vers `crates/infrastructure/src/update/manifest.rs` et la tâche 13. Ajout : si la clé publique attendue n'est pas 64 caractères hexadécimaux (le bouche-trou), arrêt avec `::error::crates/infrastructure/update-signing-key.pub n'a pas la clé publique de release (bouche-trou) : voir le plan du jalon 5, tâche 13`.
- Créer : `scripts/build-site.sh`. La clé publique se lit dans `"${UPDATE_PUBLIC_KEY_FILE:-crates/infrastructure/update-signing-key.pub}"`, pour l'essai local et la CI avec la clé d'essai ; `cp scripts/install.sh scripts/install.ps1 site/` ; `cp assets/icon.png site/icon.png`.
- Créer : `scripts/build-pages.py`. `KINDS` vaut `(".msi", "windows", "Windows", "Installateur .msi — recommandé, Windows 10 et 11")`, `("windows", "windows", "Windows", "Exécutable .exe, sans installation")`, `("linux-x64", "linux", "Linux", "Binaire x86_64, X11 et Wayland")` et `("macos-arm64", "macos", "macOS", "Binaire, Apple Silicon")`. Le reste tel quel.
- Créer : `scripts/install.ps1`. Base `https://ajustor.github.io/shellingUnicorns`, asset `shellingUnicorns-windows-x64.exe`, dossier `%LOCALAPPDATA%\Programs\shellingUnicorns`, exe `shelling-unicorns.exe`, raccourci `shellingUnicorns.lnk`. Avec le bloc du runtime Visual C++ de dictatingUnicorns (question 5), commentaire adapté (le runtime C de Rust sous Windows) ; sans la phrase sur le modèle de 490 Mo. Dernière ligne : « shellingUnicorns v… installé. Lancez-le depuis le menu Démarrer. »
- Créer : `scripts/install.sh`. Base de même, `SHELLINGUNICORNS_INSTALL_DIR` (défaut `~/.local/bin`), cas `Linux-x86_64` et `Darwin-arm64`, installé en `$DIR/shelling-unicorns`. `.desktop` : `Name=shellingUnicorns`, `Comment=Terminal rapide et léger`, `Exec=$DIR/shelling-unicorns`, `Icon=shellingUnicorns`, `Categories=System;TerminalEmulator;`. Sous macOS, une ligne sur la quarantaine (`xattr -d com.apple.quarantine`) si Gatekeeper bloque. Sans la phrase du modèle.

- [ ] **Étape 1 :** écrire les scripts.
- [ ] **Étape 2 : signature avec la clé d'essai.** Re-signer la fixture (tâche 5, étape 5) avec **notre** `scripts/sign-manifest.py`, puis vérifier que le test passe toujours : `RUSTC_WRAPPER= rtk cargo test -p infrastructure un_manifeste_signe_par_le_script`. Vérifier aussi que le script refuse le bouche-trou :

```bash
F=crates/infrastructure/tests/fixtures
echo '{"version":"0.0.0","notes":"","page_url":"https://example.test/","assets":[]}' > "$SCRATCH/probe.json"
UPDATE_SIGNING_KEY="$(cat $F/test-signing-key.pem)" python scripts/sign-manifest.py "$SCRATCH/probe.json" crates/infrastructure/update-signing-key.pub
# attendu : ::error:: … bouche-trou …, code ≠ 0
```

- [ ] **Étape 3 : site local**, dans le scratchpad : faux artefacts (quatre petits fichiers aux noms des assets), clé d'essai :

```bash
cd /c/Users/alexa/dev/perso/tools/shellingUnicorns
A="$SCRATCH/artefacts"; mkdir -p "$A"
for n in shellingUnicorns-setup.msi shellingUnicorns-windows-x64.exe shellingUnicorns-linux-x64 \
         shellingUnicorns-macos-arm64; do echo "$n" > "$A/$n"; done
UPDATE_PUBLIC_KEY_FILE=crates/infrastructure/tests/fixtures/test-signing-key.pub \
UPDATE_SIGNING_KEY="$(cat crates/infrastructure/tests/fixtures/test-signing-key.pem)" \
  bash scripts/build-site.sh v0.1.0 https://ajustor.github.io/shellingUnicorns "$A"
ls site site/download/v0.1.0 && jq '.version, (.assets | length), (.signature | length)' site/latest.json
# "0.1.0", 4, 128
```

Puis **supprimer `site/`**, et l'ajouter à `.gitignore`. Le `latest.json` produit se vérifie avec un test jetable (non commité) qui appelle `manifest::verify` avec la clé d'essai, ou par la relecture de la signature avec `openssl pkeyutl -verify -rawin`. Noter la commande utilisée.

- [ ] **Étape 4 : portes, commit** `feat(scripts): site, manifeste signé, notes de version, installation en une ligne`.

---

### Tâche 12 : page de téléchargement et workflows

**Fichiers :**
- Créer : `pages/index.html`, repris de dictatingUnicorns (818 lignes, même gabarit, mêmes marqueurs `{{version}}`, `{{downloads}}`, `{{notes}}`, `{{history}}`). Changements :
  - titre, description, `og:title` : shellingUnicorns, « le terminal rapide et léger de la suite Unicorns » ;
  - `--micro` → `--invite`, et l'onde du micro sous le logo devient un curseur `_` qui clignote (CSS seul ; `prefers-reduced-motion` respecté comme l'animation d'origine) ;
  - les arguments : rendu GPU, 24 bits et emoji, configuration TOML relue à chaud, mises à jour signées, menu contextuel de l'explorateur ;
  - les commandes d'installation `irm https://ajustor.github.io/shellingUnicorns/install.ps1 | iex` et `curl -fsSL https://ajustor.github.io/shellingUnicorns/install.sh | sh`, sans ALSA, micro ni modèle (le runtime Visual C++ reste mentionné, question 5) ;
  - pied de page « Construit en Rust avec wgpu, egui et alacritty_terminal · Licence MIT » et lien vers `https://github.com/Ajustor/shellingUnicorns` ;
  - plateformes : « Windows 10 et 11 · Linux et macOS en essai ».
- Créer : `.github/workflows/release.yml`, repris de dictatingUnicorns (mêmes actions épinglées par SHA). Changements :
  - `verify-version` : comparaison tag/`Cargo.toml` et entrée du CHANGELOG à l'identique. Nouveau pas **avant** la sonde de signature, sur le dry run aussi :

```yaml
      - name: Refuse the placeholder public key
        run: |
          if grep -q 'CLE-PUBLIQUE-A-FOURNIR' crates/infrastructure/update-signing-key.pub; then
            echo "::error::crates/infrastructure/update-signing-key.pub is still the placeholder (see docs/superpowers/plans/2026-12-24-jalon-5-publication.md, task 13)"
            exit 1
          fi
```

  > **Note de la revue des tâches 4 à 8** : ce pas, **et** le refus d'une clé publique qui ne correspond pas au secret `UPDATE_SIGNING_KEY` (le contrôle de `scripts/sign-manifest.py`, à faire passer par le dry run), sont à faire ici. Voir `docs/superpowers/notes-jalon-5.md`.

  - matrice `build` : `binary: shelling-unicorns` (`.exe` sous Windows), artefacts `shellingUnicorns-linux-x64` (conteneur `ubuntu:22.04`), `shellingUnicorns-macos-arm64` (`macos-latest`), `shellingUnicorns-windows-x64.exe`, comme dictatingUnicorns (macOS x64 : question 4) ;
  - paquets du conteneur Linux : **pas** la liste de whisper/cpal. Partir de `git curl ca-certificates build-essential pkg-config file cmake clang perl` et n'ajouter que ce que la compilation demande (aws-lc-sys, winit et arboard chargent X11 et Wayland à l'exécution). Contrôle glibc ≤ 2.35 tel quel ;
  - MSI : installer `wix` 5.0.2 **et** `wix extension add -g WixToolset.UI.wixext/5.0.2`, puis `./scripts/build-msi.ps1 -Version $version -Out shellingUnicorns-setup.msi`, artefact `shellingUnicorns-setup-msi` ;
  - `release` : `name: shellingUnicorns ${{ github.ref_name }}`. `pages` à l'identique.
- Créer : `.github/workflows/pages.yml`, tel quel (chemins surveillés identiques).
- Modifier : `.github/workflows/ci.yml`. Nouveau job `site` (ubuntu) qui, **sans secret**, lance l'essai de la tâche 11, étape 3 : faux artefacts, clé d'essai, `build-site.sh`. Il vérifie aussi `python3 scripts/changelog.py CHANGELOG.md "v$(grep -m1 '^version = ' Cargo.toml | cut -d'"' -f2)"`. Les scripts de publication sont ainsi essayés à chaque poussée.

- [ ] **Étape 1 :** écrire la page, puis rendre le site local (tâche 11, étape 3) et regarder `site/index.html`. Ouvrir le fichier local dans le navigateur intégré est permis ; ne pas mettre de fenêtre au premier plan. Vérifier les cartes (4), les notes, la détection de l'OS et les commandes.
- [ ] **Étape 2 :** écrire les workflows ; les valider avec `actionlint` s'il est installé (sinon, relecture attentive : YAML, `if:`, chemins des artefacts).
- [ ] **Étape 3 : portes, commit** `feat(ci): release.yml, pages.yml, essai du site en CI, page de téléchargement`.

---

### Tâche 13 : ÉTAPE DE L'UTILISATEUR — clé de signature, secret, GitHub Pages

À faire par l'utilisateur, une seule fois. **La clé privée ne doit jamais entrer dans le dépôt ni dans une conversation.** L'agent prépare cette étape et l'attend ; il ne génère pas la clé à la place de l'utilisateur.

1. Générer la paire, dans Git Bash et **hors du dépôt** (commandes vérifiées avec OpenSSL 3.5.5 de Git Bash) :

```bash
cd ~                       # surtout pas dans le dépôt
openssl genpkey -algorithm ed25519 -out shellingUnicorns-update-signing-key.pem
openssl pkey -in shellingUnicorns-update-signing-key.pem -pubout -outform DER | tail -c 32 | xxd -p -c 32
```

La dernière commande affiche la clé publique : 64 caractères hexadécimaux, sur une ligne.

2. Mettre ces 64 caractères dans `crates/infrastructure/update-signing-key.pub`, à la place de `CLE-PUBLIQUE-A-FOURNIR` (une ligne, sans autre texte). Commit : `chore: clé publique des mises à jour`.
3. Ajouter la clé privée comme secret du dépôt : GitHub → Ajustor/shellingUnicorns → Settings → Secrets and variables → Actions → New repository secret. Nom : `UPDATE_SIGNING_KEY`. Valeur : **tout** le contenu du `.pem`, lignes `-----BEGIN PRIVATE KEY-----` et `-----END PRIVATE KEY-----` comprises. (`gh` n'est pas installé ici, d'où l'interface web.)
4. Activer GitHub Pages : Settings → Pages → Build and deployment → Source : **GitHub Actions**.
   Puis autoriser les tags à déployer : Settings → Environments → `github-pages` → Deployment branches and tags → **Add deployment branch or tag rule** → type **Tag**, motif `v*`. Sans cette règle, l'environnement n'accepte que la branche par défaut, et le job `pages` de `release.yml` échoue sur le tag (« Tag "v0.1.0" is not allowed to deploy to github-pages due to environment protection rules »). Si c'est déjà arrivé : ajouter la règle, puis relancer le job en échec (Actions → le run du tag → Re-run failed jobs), ou lancer `pages.yml` à la main (Actions → Pages → Run workflow), qui reconstruit le site depuis la dernière release.
5. Garder le `.pem` en lieu sûr, hors du dépôt (gestionnaire de mots de passe). Le perdre empêcherait de publier des mises à jour acceptées par les copies installées.
6. Vérifier en local que la paire et le fichier s'accordent :

```bash
cd /c/Users/alexa/dev/perso/tools/shellingUnicorns
echo '{"version":"0.0.0","notes":"","page_url":"https://example.test/","assets":[]}' > /tmp/probe.json
UPDATE_SIGNING_KEY="$(cat ~/shellingUnicorns-update-signing-key.pem)" \
  python scripts/sign-manifest.py /tmp/probe.json crates/infrastructure/update-signing-key.pub && echo OK
```

Après le commit de la clé publique, les tests restent verts sans autre changement : `la_cle_integree_est_le_bouche_trou_ou_32_octets` accepte les deux, et la fixture est signée par la clé d'essai.

---

### Tâche 14 : vérifications du jalon

- [ ] **Portes** sur l'arbre complet, plus `cargo llvm-cov -p domain --fail-under-lines 90 --summary-only` si `cargo-llvm-cov` est installé (sinon, la CI le fait).
- [ ] **Release locale** : `RUSTC_WRAPPER= cargo build --release -p app`. Démarrage et mémoire, 3 essais chacun (`scripts/mesure-demarrage.ps1`), comparés au jalon 4e : pas d'écart notable. Avec le bouche-trou, le fil des mises à jour ne démarre pas (journal).
- [ ] **`docs/verifications-v0.1.md`** : nouvelle section « Publication (jalon 5) », à faire par l'utilisateur sous Windows :
  - installation du MSI (UAC), arbre des fonctionnalités avec « Ouvrir shellingUnicorns ici » coché ;
  - clic droit sur un dossier → le shell s'ouvre dedans ; clic droit dans le fond d'un dossier → idem ; **à la racine `C:\`** (fond de `C:\`) → le shell est en `C:\` ;
  - nom avec espaces et accents (`C:\Mes documents\été`) ;
  - réinstallation avec l'option décochée → l'entrée disparaît ; mise à jour `/passive` ensuite → elle reste absente ;
  - icône dans l'explorateur, le menu Démarrer, la barre des tâches, la barre de titre ;
  - `shelling-unicorns -d .. -e cmd` depuis un terminal.
  
  Sous macOS et Linux : `install.sh`, icône de la fenêtre (X11), `.desktop` (Linux).
- [ ] **Notes** (`docs/superpowers/notes-jalons-3-4.md` → nouvelle section « Publication (jalon 5) ») : les écarts ci-dessus et les choix faits ; ce qui reste (pas de vérification à la demande ; dossier courant non gardé au redémarrage ; erreur de mise à jour seulement journalisée ; bundle macOS non signé).
- [ ] **Commit** `docs: vérifications et notes du jalon 5`. Ne pas pousser. Rapport à l'utilisateur : liste des tâches, aperçu de l'icône, ce qui attend la tâche 13.

---

### Tâche 15 : APRÈS LE JALON — étapes de l'utilisateur (dry run, v0.1.0, essai de la v0.1.1)

Rien ici n'est fait par l'agent. Ordre :

1. **Liste macOS et Linux** de `docs/verifications-v0.1.md` (décidé le 23/12/2026 : l'utilisateur, avant la release).
2. **Tâche 13** faite (clé publique commitée, secret, Pages).
3. Fusionner `jalon-5-publication` dans `master` et pousser. La CI doit être verte sur les trois OS et le job `site` aussi. `pages.yml` se lance et s'arrête proprement (« No stable release yet »).
4. **Dry run** : Actions → Release → Run workflow (branche `master`). Il ne publie rien. Vérifier : `verify-version` passe (bouche-trou refusé, signature sondée), les trois binaires et le MSI sont construits, le binaire Linux demande glibc ≤ 2.35. Télécharger le MSI produit et l'installer pour la section « Publication » de la liste.
5. Mettre la date du jour dans `## [0.1.0] - AAAA-MM-JJ` du CHANGELOG, commit, puis `git tag v0.1.0 && git push origin v0.1.0`. Vérifier la release GitHub (4 fichiers : trois binaires et le MSI), `https://ajustor.github.io/shellingUnicorns/` et `https://ajustor.github.io/shellingUnicorns/latest.json` (champ `signature` présent).
6. **Critère de sortie du brief : la v0.1.1 s'installe toute seule sur une machine en v0.1.0.**
   - a. Installer la v0.1.0 de deux façons : le MSI (Program Files) et `irm …/install.ps1 | iex` (copie portable dans `%LOCALAPPDATA%\Programs\shellingUnicorns`). Laisser `updates` à `automatic`.
   - b. Sur `master` : version `0.1.1` dans `Cargo.toml`, entrée `## [0.1.1] - …` dans le CHANGELOG (par exemple « Essai de la mise à jour automatique »), commit, tag `v0.1.1`, push. Attendre la fin de `release.yml` (le site sert alors `latest.json` en 0.1.1).
   - c. Lancer chaque copie v0.1.0 et attendre (premier contrôle à 20 s, plus le téléchargement) : compter une trentaine de secondes.
     - **Copie portable** : la pastille dit « v0.1.1 prête ». `shelling-unicorns.exe.old` est à côté de l'exe, et `shelling-unicorns.exe.update-state`, à côté aussi, contient `pending 0.1.1`.
     - **MSI** : la pastille dit « v0.1.1 prête », info-bulle « … s'installera à la fermeture ».
   - d. **Le terminal ne redémarre pas seul** : rien ne se ferme, les shells continuent.
   - d′. **Plusieurs fenêtres** (à préparer avant l'étape b : deux fenêtres de la copie portable ouvertes à quelques secondes d'écart). Une seule remplace l'exe : un seul `.old`, et le journal de l'autre dit qu'elle est déjà installée. Les deux montrent « v0.1.1 prête ». Côté MSI, avec deux fenêtres ouvertes : en fermer une ne lance pas `msiexec`, qui attend la fermeture de la dernière, et aucune fenêtre ni aucun shell n'est fermé par l'installeur.
   - e. Copie portable : cliquer la pastille ; le dialogue demande confirmation (un shell tourne). « Annuler » ne fait rien. « Redémarrer » relance : `(Get-Item <exe>).VersionInfo.ProductVersion` (ou l'info-bulle) dit 0.1.1 (`--version` n'écrit rien dans une console en release sous Windows), puis `.update-state` et `.old` disparaissent après la première image.
   - f. MSI : fermer la fenêtre normalement. `msiexec` affiche la demande UAC et une barre de progression, **l'app ne se rouvre pas**, et le prochain lancement est en 0.1.1. Une autre fois (si l'on refait l'essai avec une 0.1.2), passer par « Redémarrer maintenant » : l'app se rouvre après l'installation. Le choix du menu contextuel est conservé.
   - g. **Retour au `.old`** (copie portable, facultatif mais recommandé). Le binaire n'a aucun moyen de planter exprès, et c'est voulu. On simule donc l'état laissé par un plantage :
     1. une fois en 0.1.1, copier la **v0.1.0** (téléchargée depuis la release) en `shelling-unicorns.exe.old` à côté de l'exe ;
     2. écrire `started 0.1.1 1` dans `shelling-unicorns.exe.update-state`, à côté de l'exe (une heure ancienne : plus de 20 s) ;
     3. lancer la v0.1.1 avec `RUST_LOG=info` et la sortie d'erreur redirigée.
     
     Attendu : le journal dit « la version 0.1.1 a planté avant sa première image : retour à la précédente », la v0.1.0 se relance, `.update-state` contient `rolled-back 0.1.1`, et la pastille dit « v0.1.1 disponible » (politique forcée à `notify`) au lieu de la réinstaller. Remettre ensuite la 0.1.1 à la main (`install.ps1`) : `.update-state` disparaît au lancement suivant.
   - h. Avec `updates = "off"` dans `config.toml` : aucune requête. Le journal ne montre aucun contrôle, et un pare-feu ou Resource Monitor ne montre aucune connexion.
7. Rapporter le résultat. Le jalon 5 est fini quand 5 et 6 passent.
