//! La garde de l'essai ne vaut que pour le chemin qui ouvre une fenêtre :
//! `--help`, `--version` et une erreur d'usage sortent sans marquer
//! `started` ni remettre `.old`. Essayé sur une **copie** du binaire dans
//! un dossier temporaire (jamais celui de target/), sans fenêtre. Un seul
//! test, une seule copie, lancements l'un après l'autre (pas de « Text
//! file busy » sous Linux).

use std::path::{Path, PathBuf};
use std::process::Command;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn beside(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

#[test]
fn sans_fenetre_la_garde_ne_touche_a_rien() {
    let dir = tempfile::tempdir().expect("dossier");
    let name = if cfg!(windows) {
        "shelling-unicorns.exe"
    } else {
        "shelling-unicorns"
    };
    let exe = dir.path().join(name);
    std::fs::copy(env!("CARGO_BIN_EXE_shelling-unicorns"), &exe).expect("copie");
    // Une copie aussi : si la garde la remettait à tort, ce serait le même
    // programme.
    std::fs::copy(&exe, beside(&exe, ".old")).expect("old");
    let exe_before = std::fs::read(&exe).expect("exe");
    let run = |args: &[&str]| {
        Command::new(&exe)
            .args(args)
            // Jamais le vrai dossier de configuration.
            .env("SHELLING_UNICORNS_CONFIG_DIR", dir.path().join("config"))
            .env("RUST_LOG", "off")
            .output()
            .expect("lancé")
    };

    let version = run(&["--version"]);
    assert_eq!(
        String::from_utf8_lossy(&version.stdout).trim(),
        format!("shellingUnicorns {VERSION}")
    );

    let cases: [(&[&str], bool); 4] = [
        (&["--help"], true),
        (&["--version"], true),
        (&["--pas-une-option"], false),
        (&["-e"], false),
    ];
    for (args, succeeds) in cases {
        // Un lancement en attente, puis un plantage d'il y a longtemps avec
        // `.old` : ouvrir une fenêtre marquerait l'un et remettrait l'autre.
        for state in [
            format!("pending {VERSION}\n"),
            format!("started {VERSION} 1\n"),
        ] {
            std::fs::write(beside(&exe, ".update-state"), &state).expect("état");
            let out = run(args);
            assert_eq!(out.status.success(), succeeds, "{args:?} : {out:?}");
            assert_eq!(
                std::fs::read_to_string(beside(&exe, ".update-state")).expect("état"),
                state,
                "{args:?}"
            );
            assert_eq!(std::fs::read(&exe).expect("exe"), exe_before, "{args:?}");
            assert_eq!(
                std::fs::read(beside(&exe, ".old")).expect("old"),
                exe_before,
                "{args:?}"
            );
            assert!(!beside(&exe, ".update-lock").exists());
        }
    }
}
