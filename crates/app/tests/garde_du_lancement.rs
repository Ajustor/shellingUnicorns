//! La garde de l'essai ne vaut que pour le chemin qui ouvre une fenêtre :
//! `--help`, `--version` et une erreur d'usage sortent sans marquer
//! `started` ni remettre `.old`. Essayé sur une **copie** du binaire dans
//! un dossier temporaire (jamais celui de target/), sans fenêtre.

use std::path::{Path, PathBuf};
use std::process::Command;

use rstest::rstest;

const VERSION: &str = env!("CARGO_PKG_VERSION");

struct Copy {
    dir: tempfile::TempDir,
    exe: PathBuf,
}

fn beside(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

/// Le binaire copié, `state` à côté, et un `.old` (une copie aussi : si la
/// garde le remettait à tort, ce serait le même programme).
fn copy(state: &str) -> Copy {
    let dir = tempfile::tempdir().expect("dossier");
    let name = if cfg!(windows) {
        "shelling-unicorns.exe"
    } else {
        "shelling-unicorns"
    };
    let exe = dir.path().join(name);
    std::fs::copy(env!("CARGO_BIN_EXE_shelling-unicorns"), &exe).expect("copie");
    std::fs::copy(&exe, beside(&exe, ".old")).expect("old");
    std::fs::write(beside(&exe, ".update-state"), state).expect("état");
    Copy { dir, exe }
}

fn run(c: &Copy, args: &[&str]) -> std::process::Output {
    Command::new(&c.exe)
        .args(args)
        // Jamais le vrai dossier de configuration.
        .env("SHELLING_UNICORNS_CONFIG_DIR", c.dir.path().join("config"))
        .env("RUST_LOG", "off")
        .output()
        .expect("lancé")
}

#[rstest]
#[case::aide(&["--help"], true)]
#[case::version(&["--version"], true)]
#[case::option_inconnue(&["--pas-une-option"], false)]
#[case::e_sans_programme(&["-e"], false)]
fn sans_fenetre_la_garde_ne_touche_a_rien(#[case] args: &[&str], #[case] succeeds: bool) {
    // Un lancement en attente, et un plantage d'il y a longtemps avec
    // `.old` : ouvrir une fenêtre marquerait l'un et remettrait l'autre.
    let c = copy("");
    for state in [
        format!("pending {VERSION}\n"),
        format!("started {VERSION} 1\n"),
    ] {
        std::fs::write(beside(&c.exe, ".update-state"), &state).expect("état");
        let exe_before = std::fs::read(&c.exe).expect("exe");
        let old_before = std::fs::read(beside(&c.exe, ".old")).expect("old");
        let out = run(&c, args);
        assert_eq!(out.status.success(), succeeds, "{args:?} : {out:?}");
        assert_eq!(
            std::fs::read_to_string(beside(&c.exe, ".update-state")).expect("état"),
            state,
            "{args:?}"
        );
        assert_eq!(std::fs::read(&c.exe).expect("exe"), exe_before);
        assert_eq!(
            std::fs::read(beside(&c.exe, ".old")).expect("old"),
            old_before
        );
        assert!(!beside(&c.exe, ".update-lock").exists());
    }
}

#[test]
fn la_version_est_celle_du_paquet() {
    let c = copy("");
    let out = run(&c, &["--version"]);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        format!("shellingUnicorns {VERSION}")
    );
}
