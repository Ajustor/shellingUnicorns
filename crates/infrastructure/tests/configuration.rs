//! Jalon 4c : config.toml et les thèmes sur le disque (dossiers temporaires,
//! jamais le vrai dossier de configuration).

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use application::ports::ConfigStore;
use application::use_cases::load_config::LoadConfig;
use domain::color::Rgb;
use domain::config::Config;
use domain::config::ConfigIssue;
use domain::keys::Platform;
use infrastructure::config::{config_dir, template, TomlConfigStore};

fn store(dir: &Path) -> TomlConfigStore {
    TomlConfigStore::new(dir.to_path_buf(), Platform::Windows)
}

fn temp() -> tempfile::TempDir {
    tempfile::tempdir().expect("dossier temporaire")
}

#[test]
fn le_dossier_donne_par_la_variable_l_emporte() {
    let system = Some(PathBuf::from("/home/u/.config"));
    assert_eq!(
        config_dir(Some(OsString::from("/essai")), system.clone()),
        Some(PathBuf::from("/essai"))
    );
    assert_eq!(
        config_dir(None, system.clone()),
        Some(PathBuf::from("/home/u/.config").join("shellingUnicorns"))
    );
    // Vide : ignorée.
    assert_eq!(
        config_dir(Some(OsString::new()), system),
        Some(PathBuf::from("/home/u/.config").join("shellingUnicorns"))
    );
    assert_eq!(config_dir(None, None), None);
}

/// Du fichier au bandeau : chaque problème porte la ligne de son entrée,
/// y compris un raccourci illisible plus bas dans [keys] et une valeur hors
/// bornes.
#[test]
fn les_problemes_lus_sur_le_disque_portent_leur_ligne() {
    let dir = temp();
    fs::write(
        dir.path().join("config.toml"),
        "[font]\nsize = 200\n\n[keys]\ncopy = \"Ctrl+Shift+C\"\nscroll_to_top = \"Ctrl+Home\"\npaste = \"Ctrl+Truc\"\n",
    )
    .expect("écriture");
    let store = store(dir.path());
    let loaded = LoadConfig {
        store: &store,
        platform: Platform::Windows,
    }
    .execute();
    let lines: Vec<(&str, &str)> = loaded
        .issues
        .iter()
        .map(|ConfigIssue { key, message }| {
            (key.as_str(), message.split(" : ").next().unwrap_or(""))
        })
        .collect();
    assert_eq!(
        lines,
        vec![("font.size", "ligne 2"), ("keys.paste", "ligne 7")],
        "{:?}",
        loaded.issues
    );
}

#[test]
fn sans_fichier_rien_n_est_lu() {
    let dir = temp();
    let store = store(&dir.path().join("absent"));
    assert_eq!(store.load(), Ok(None));
    assert_eq!(store.themes(), Default::default());
    assert_eq!(
        store.path(),
        Some(dir.path().join("absent").join("config.toml"))
    );
}

#[test]
fn un_fichier_est_lu_avec_ses_problemes() {
    let dir = temp();
    fs::write(
        dir.path().join("config.toml"),
        "theme = \"nuit\"\n[font]\nsize = 16\nfonte = 1\n",
    )
    .expect("écriture");
    let read = store(dir.path())
        .load()
        .expect("lisible")
        .expect("un fichier");
    assert_eq!(read.raw.font_size, Some(16.0));
    assert_eq!(read.raw.theme.as_deref(), Some("nuit"));
    assert_eq!(read.issues.len(), 1);
    assert_eq!(read.issues[0].key, "font.fonte");
}

#[test]
fn un_toml_invalide_est_une_erreur_avec_sa_ligne() {
    let dir = temp();
    fs::write(
        dir.path().join("config.toml"),
        "theme = \"nuit\"\nfont = \n",
    )
    .expect("écriture");
    let error = store(dir.path()).load().expect_err("illisible");
    assert!(error.to_string().starts_with("ligne 2 : "), "{error}");
}

#[test]
fn les_themes_du_dossier_themes() {
    let dir = temp();
    let themes = dir.path().join("themes");
    fs::create_dir_all(&themes).expect("dossier");
    fs::write(
        themes.join("nuit.toml"),
        "name = \"Nuit\"\nbackground = \"#101010\"\n",
    )
    .expect("écriture");
    fs::write(
        themes.join("faux.toml"),
        "background = \"bleu\"\nforeground = \"#ffffff\"\n",
    )
    .expect("écriture");
    fs::write(themes.join("casse.toml"), "name = \n").expect("écriture");
    fs::write(themes.join("notes.txt"), "pas un thème").expect("écriture");

    let read = store(dir.path()).themes();
    let names: Vec<&str> = read.themes.iter().map(|t| t.name.as_str()).collect();
    // Dans l'ordre des noms de fichiers.
    assert_eq!(names, vec!["faux", "Nuit"]);
    assert_eq!(read.themes[1].background, Rgb::hex(0x101010));
    let keys: Vec<&str> = read.issues.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(keys, vec!["themes/casse.toml", "themes/faux.toml"]);
}

#[test]
fn le_modele_est_cree_avec_son_dossier() {
    let dir = temp();
    let config = dir.path().join("neuf");
    let store = store(&config);
    let path = store.ensure_template().expect("modèle écrit");
    assert_eq!(path, config.join("config.toml"));
    let text = fs::read_to_string(&path).expect("lu");
    assert_eq!(text, template(Platform::Windows));
}

#[test]
fn le_modele_ne_remplace_jamais_un_fichier_existant() {
    let dir = temp();
    let path = dir.path().join("config.toml");
    fs::write(&path, "theme = \"nuit\"\n").expect("écriture");
    assert_eq!(store(dir.path()).ensure_template(), Ok(path.clone()));
    assert_eq!(fs::read_to_string(&path).expect("lu"), "theme = \"nuit\"\n");
}

/// Le modèle sans les « # » devant les réglages.
fn uncommented(text: &str) -> String {
    text.lines()
        .map(|line| match line.strip_prefix("# ") {
            Some(rest)
                if rest.split_once(" = ").is_some_and(|(key, _)| {
                    key.chars().all(|c| c.is_ascii_lowercase() || c == '_')
                }) =>
            {
                rest
            }
            _ => line,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn le_modele_se_relit_sans_probleme_et_donne_les_defauts() {
    for platform in [Platform::Windows, Platform::MacOs, Platform::Linux] {
        let text = template(platform);
        let dir = temp();
        fs::write(dir.path().join("config.toml"), &text).expect("écriture");
        let store = TomlConfigStore::new(dir.path().to_path_buf(), platform);
        let read = store.load().expect("lisible").expect("un fichier");
        assert!(read.issues.is_empty(), "{:?}", read.issues);

        // Chaque réglage décommenté : toujours lisible, et ce sont les défauts.
        let open = uncommented(&text);
        assert_ne!(open, text, "le modèle a des réglages en commentaire");
        fs::write(dir.path().join("config.toml"), &open).expect("écriture");
        let read = store.load().expect("lisible").expect("un fichier");
        assert!(read.issues.is_empty(), "{:?}", read.issues);
        let (config, issues) = Config::from_raw(&read.raw, platform, &[]);
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(config, Config::defaults(platform));
        for key in [
            "theme",
            "shell",
            "scrollback",
            "close_on_exit",
            "copy_on_select",
            "right_click_paste",
            "updates",
            "family",
            "size",
            "gamma",
            "copy",
            "open_settings",
            "option_as_alt",
            "style",
            "blink",
            "padding",
        ] {
            assert!(
                open.lines()
                    .any(|line| line.starts_with(&format!("{key} = "))),
                "{key} manque au modèle"
            );
        }
    }
}

mod surveillance {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use application::ports::Watch;

    /// Moins que les 2 s du jalon, débounce de 200 ms compris.
    const SOON: Duration = Duration::from_secs(2);
    /// Assez pour qu'un lot de 200 ms soit parti s'il devait partir.
    const QUIET: Duration = Duration::from_millis(1000);

    fn watch(store: &TomlConfigStore) -> (Watch, mpsc::Receiver<Instant>) {
        let (tx, rx) = mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        let watch = store
            .watch(Box::new(move || {
                let _ = tx
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .send(Instant::now());
            }))
            .expect("surveillance");
        // Laisser le temps à la surveillance de démarrer.
        std::thread::sleep(Duration::from_millis(100));
        (watch, rx)
    }

    fn assert_called(rx: &mpsc::Receiver<Instant>, what: &str) {
        let start = Instant::now();
        rx.recv_timeout(SOON)
            .unwrap_or_else(|_| panic!("pas prévenu en {SOON:?} : {what}"));
        eprintln!("{what} : prévenu en {:?}", start.elapsed());
        // Le reste du lot.
        while rx.recv_timeout(QUIET).is_ok() {}
    }

    fn assert_quiet(rx: &mpsc::Receiver<Instant>, what: &str) {
        assert!(rx.recv_timeout(QUIET).is_err(), "prévenu à tort : {what}");
    }

    #[test]
    fn une_ecriture_en_place_previent() {
        let dir = temp();
        fs::write(dir.path().join("config.toml"), "theme = \"a\"\n").expect("écriture");
        let store = store(dir.path());
        let (_watch, rx) = watch(&store);
        fs::write(dir.path().join("config.toml"), "theme = \"b\"\n").expect("écriture");
        assert_called(&rx, "écriture en place");
    }

    #[test]
    fn un_remplacement_par_renommage_previent() {
        let dir = temp();
        let path = dir.path().join("config.toml");
        fs::write(&path, "theme = \"a\"\n").expect("écriture");
        let store = store(dir.path());
        let (_watch, rx) = watch(&store);
        let tmp = dir.path().join("config.toml.tmp");
        fs::write(&tmp, "theme = \"b\"\n").expect("écriture");
        fs::rename(&tmp, &path).expect("renommage");
        assert_called(&rx, "remplacement par renommage");
    }

    #[test]
    fn un_theme_modifie_ou_ajoute_previent() {
        let dir = temp();
        let themes = dir.path().join("themes");
        fs::create_dir_all(&themes).expect("dossier");
        fs::write(themes.join("nuit.toml"), "background = \"#000000\"\n").expect("écriture");
        let store = store(dir.path());
        let (_watch, rx) = watch(&store);
        fs::write(themes.join("nuit.toml"), "background = \"#101010\"\n").expect("écriture");
        assert_called(&rx, "thème modifié");
        fs::write(themes.join("jour.toml"), "background = \"#ffffff\"\n").expect("écriture");
        assert_called(&rx, "thème ajouté");
    }

    #[test]
    fn un_dossier_themes_cree_ensuite_est_surveille() {
        let dir = temp();
        let store = store(dir.path());
        let (_watch, rx) = watch(&store);
        let themes = dir.path().join("themes");
        fs::create_dir_all(&themes).expect("dossier");
        // La création du dossier peut prévenir ; on la laisse passer.
        while rx.recv_timeout(QUIET).is_ok() {}
        fs::write(themes.join("nuit.toml"), "background = \"#101010\"\n").expect("écriture");
        assert_called(&rx, "thème dans un dossier créé ensuite");
    }

    #[test]
    fn un_fichier_sans_rapport_ne_previent_pas() {
        let dir = temp();
        fs::create_dir_all(dir.path().join("themes")).expect("dossier");
        let store = store(dir.path());
        let (_watch, rx) = watch(&store);
        fs::write(dir.path().join("autre.txt"), "rien").expect("écriture");
        fs::write(dir.path().join("themes").join("notes.txt"), "rien").expect("écriture");
        assert_quiet(&rx, "autre.txt");
    }

    /// Un dossier donné en relatif (SHELLING_UNICORNS_CONFIG_DIR=conf) :
    /// le système rapporte des chemins absolus, ils comptent quand même.
    #[test]
    fn un_dossier_relatif_previent_aussi() {
        let cwd = std::env::current_dir().expect("dossier courant");
        let dir = tempfile::tempdir_in(&cwd).expect("dossier temporaire");
        let relative = dir
            .path()
            .strip_prefix(&cwd)
            .expect("sous le dossier courant");
        assert!(relative.is_relative());
        let store = TomlConfigStore::new(relative.to_path_buf(), Platform::Windows);
        let (_watch, rx) = watch(&store);
        fs::write(dir.path().join("config.toml"), "theme = \"b\"\n").expect("écriture");
        assert_called(&rx, "config.toml d'un dossier relatif");
    }

    #[test]
    fn une_copie_rangee_plus_bas_ne_previent_pas() {
        let dir = temp();
        fs::create_dir_all(dir.path().join("backup")).expect("dossier");
        fs::create_dir_all(dir.path().join("old").join("themes")).expect("dossier");
        let store = store(dir.path());
        let (_watch, rx) = watch(&store);
        fs::write(
            dir.path().join("backup").join("config.toml"),
            "theme = \"b\"\n",
        )
        .expect("écriture");
        fs::write(
            dir.path().join("old").join("themes").join("x.toml"),
            "foreground = \"#ffffff\"\n",
        )
        .expect("écriture");
        assert_quiet(&rx, "backup/config.toml et old/themes/x.toml");
    }

    #[test]
    fn lacher_la_garde_arrete_tout() {
        let dir = temp();
        let store = store(dir.path());
        let (watch, rx) = watch(&store);
        drop(watch);
        fs::write(dir.path().join("config.toml"), "theme = \"b\"\n").expect("écriture");
        assert_quiet(&rx, "après l'arrêt");
    }

    #[test]
    fn un_dossier_absent_est_cree_vide_avant_d_etre_surveille() {
        let dir = temp();
        let config = dir.path().join("neuf");
        let store = store(&config);
        let (_watch, rx) = watch(&store);
        assert!(config.is_dir());
        assert!(!config.join("config.toml").exists(), "pas de modèle");
        fs::write(config.join("config.toml"), "theme = \"b\"\n").expect("écriture");
        assert_called(&rx, "premier fichier");
    }
}
