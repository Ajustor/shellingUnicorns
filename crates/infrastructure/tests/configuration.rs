//! Jalon 4c : config.toml et les thèmes sur le disque (dossiers temporaires,
//! jamais le vrai dossier de configuration).

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use application::ports::ConfigStore;
use domain::color::Rgb;
use domain::config::Config;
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
        ] {
            assert!(
                open.lines()
                    .any(|line| line.starts_with(&format!("{key} = "))),
                "{key} manque au modèle"
            );
        }
    }
}
