//! Mettre en place un téléchargement vérifié : l'exécutable remplacé (effet
//! au prochain lancement), avec une copie `<exe>.old` pour revenir en
//! arrière, ou le `.msi` posé de côté puis lancé par `msiexec /passive` une
//! fois toutes les fenêtres fermées. Repris de dictatingUnicorns.
//!
//! Le chemin de l'exécutable est toujours passé en paramètre (capturé une
//! fois au lancement) ; le dernier geste, l'échange des fichiers, passe par
//! une fonction [`Swap`] : `self_replace` dans l'app, un simple renommage
//! dans les tests (qui ne remplacent jamais leur propre exécutable).

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use application::errors::UpdateError;
use sha2::{Digest, Sha256};

use super::manifest::InstallKind;

/// Le préfixe des fichiers et dossiers de transit.
pub const STAGING_PREFIX: &str = "shellingUnicorns-update";

/// Un verrou plus vieux (plantage pendant une installation) est repris.
const STALE_LOCK_SECS: u64 = 60 * 60;

pub(crate) fn install_error(e: impl std::fmt::Display) -> UpdateError {
    UpdateError::Install(e.to_string())
}

/// Met le fichier `staged` à la place de l'exécutable `exe`.
pub type Swap = fn(staged: &Path, exe: &Path) -> Result<(), UpdateError>;

/// L'échange de l'app : `self_replace`, qui remplace l'exécutable **en
/// cours** (il relit `current_exe()` lui-même ; `exe` en est la copie
/// capturée au lancement). Jamais appelé par un test.
pub fn self_replace_swap(staged: &Path, _exe: &Path) -> Result<(), UpdateError> {
    self_replace::self_replace(staged).map_err(install_error)
}

/// `<chemin complet>` suivi de `suffix` (`a.exe` → `a.exe.old`).
fn beside(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(exe.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}

/// La copie de l'exécutable d'avant la mise à jour.
pub fn old_path(exe: &Path) -> PathBuf {
    beside(exe, ".old")
}

/// L'état de l'essai d'une nouvelle version, propre à cette copie.
pub fn state_path(exe: &Path) -> PathBuf {
    beside(exe, ".update-state")
}

/// Le verrou du remplacement (plusieurs fenêtres, chacune son fil).
pub fn lock_path(exe: &Path) -> PathBuf {
    beside(exe, ".update-lock")
}

/// Un verrou de cet âge (secondes) est-il celui d'une installation morte ?
pub fn lock_is_stale(age_secs: u64) -> bool {
    age_secs > STALE_LOCK_SECS
}

/// Le verrou tenu : effacé en sortant de portée, quoi qu'il arrive.
#[derive(Debug)]
pub struct LockGuard(PathBuf);

impl Drop for LockGuard {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_file(&self.0) {
            log::warn!(
                "mises à jour : verrou {} non effacé : {e}",
                self.0.display()
            );
        }
    }
}

fn create_lock(path: &Path) -> std::io::Result<LockGuard> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(|_| LockGuard(path.to_path_buf()))
}

/// Prend le verrou par création exclusive. Déjà pris : une autre fenêtre
/// installe (erreur), sauf s'il est périmé (repris une fois).
pub fn take_lock(path: &Path) -> Result<LockGuard, UpdateError> {
    match create_lock(path) {
        Ok(guard) => Ok(guard),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            let age = std::fs::metadata(path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|at| SystemTime::now().duration_since(at).ok())
                .map_or(0, |d: Duration| d.as_secs());
            if !lock_is_stale(age) {
                return Err(UpdateError::Install(
                    "une autre fenêtre installe déjà".into(),
                ));
            }
            log::warn!("mises à jour : verrou périmé ({age} s), repris");
            std::fs::remove_file(path).map_err(install_error)?;
            create_lock(path).map_err(install_error)
        }
        Err(e) => Err(install_error(e)),
    }
}

/// Les installations MSI vivent dans Program Files : l'installeur doit
/// faire la mise à jour.
pub fn kind_for_location(exe: Option<&Path>, program_files: Option<OsString>) -> InstallKind {
    let in_program_files = exe
        .and_then(|exe| Some(exe.starts_with(program_files?)))
        .unwrap_or(false);
    if in_program_files {
        InstallKind::Msi
    } else {
        InstallKind::ReplaceBinary
    }
}

/// Comment se met à jour la copie `exe`.
pub fn install_kind(exe: &Path) -> InstallKind {
    if cfg!(windows) {
        kind_for_location(Some(exe), std::env::var_os("ProgramFiles"))
    } else {
        InstallKind::ReplaceBinary
    }
}

/// `bytes` doit avoir le SHA-256 que donne le manifeste signé.
pub fn verify_digest(bytes: &[u8], expected: &str) -> Result<(), UpdateError> {
    if expected.trim().is_empty() {
        return Err(UpdateError::Refused("pas d'empreinte SHA-256".into()));
    }
    let actual: String = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if actual.eq_ignore_ascii_case(expected.trim()) {
        Ok(())
    } else {
        Err(UpdateError::Refused(format!(
            "empreinte SHA-256 fausse ({actual} au lieu de {expected})"
        )))
    }
}

/// Écrit le `.msi` dans un nouveau dossier privé qui survit à l'app, pour
/// que `msiexec` le lise après sa fermeture. `parent` : le dossier
/// temporaire du système si `None`. `name` est un nom fixe de l'app.
pub fn stage_msi(name: &str, bytes: &[u8], parent: Option<&Path>) -> Result<PathBuf, UpdateError> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(STAGING_PREFIX);
    let dir = match parent {
        Some(parent) => builder.tempdir_in(parent),
        None => builder.tempdir(),
    }
    .map_err(install_error)?;
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).map_err(install_error)?;
    let _kept = dir.keep();
    Ok(path)
}

/// Remplace `exe` par `bytes` : écrits d'abord à côté (même disque), puis
/// `exe` copié en `<exe>.old`, puis l'échange. Si l'échange échoue, la
/// copie `.old` est retirée (rien n'a changé) ; si l'échange a laissé
/// `exe` absent (sous Windows, `self_replace` déplace l'exécutable avant
/// de copier le nouveau), `.old` est remis à sa place.
pub fn replace_binary_with(bytes: &[u8], exe: &Path, swap: Swap) -> Result<(), UpdateError> {
    use std::io::Write;

    let dir = exe
        .parent()
        .ok_or_else(|| install_error("dossier de l'application introuvable"))?;
    let mut file = tempfile::Builder::new()
        .prefix(STAGING_PREFIX)
        .tempfile_in(dir)
        .map_err(install_error)?;
    file.write_all(bytes)
        .and_then(|()| file.flush())
        .map_err(install_error)?;
    let staged = file.into_temp_path();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755))
            .map_err(install_error)?;
    }
    let old = old_path(exe);
    // Permissions comprises sous Unix.
    std::fs::copy(exe, &old).map_err(install_error)?;
    if let Err(e) = swap(&staged, exe) {
        if exe.exists() {
            if let Err(removed) = std::fs::remove_file(&old) {
                log::warn!("mises à jour : {} non retiré : {removed}", old.display());
            }
        } else if let Err(restored) = std::fs::rename(&old, exe) {
            log::error!(
                "mises à jour : {} absent et {} non remis : {restored}",
                exe.display(),
                old.display()
            );
        }
        return Err(e);
    }
    Ok(())
}

/// Remplace l'exécutable en cours (`exe`, capturé au lancement).
pub fn replace_binary(bytes: &[u8], exe: &Path) -> Result<(), UpdateError> {
    replace_binary_with(bytes, exe, self_replace_swap)
}

/// Remet `old` à la place de `exe`, puis le retire.
pub fn restore_previous_with(old: &Path, exe: &Path, swap: Swap) -> Result<(), UpdateError> {
    swap(old, exe)?;
    match std::fs::remove_file(old) {
        Err(e) if e.kind() != ErrorKind::NotFound => {
            log::warn!("mises à jour : {} non retiré : {e}", old.display());
        }
        _ => {}
    }
    Ok(())
}

/// Le retour à la version d'avant, dans l'app (`self_replace`).
pub fn restore_previous(old: &Path, exe: &Path) -> Result<(), UpdateError> {
    restore_previous_with(old, exe, self_replace_swap)
}

/// Lance le script du `.msi` (voir [`msi_script`]), détaché.
pub fn run_msi(msi: &Path, exe: &Path, version: &str, relaunch: bool) -> std::io::Result<()> {
    let mut cmd = std::process::Command::new(powershell_exe());
    cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden"])
        .arg("-EncodedCommand")
        .arg(encode_powershell_command(&msi_script(
            msi, exe, version, relaunch,
        )));
    detached(&mut cmd);
    cmd.spawn().map(|_| ())
}

/// Windows PowerShell par son chemin complet : le `PATH` peut être abîmé.
fn powershell_exe() -> PathBuf {
    let root =
        std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let exe = root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    if exe.is_file() {
        exe
    } else {
        PathBuf::from("powershell.exe")
    }
}

/// Aucun descripteur hérité, et sous Windows pas de console.
pub(crate) fn detached(cmd: &mut std::process::Command) {
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
}

/// Le PowerShell qui installe `msi` : il attend que toutes les fenêtres
/// de l'app soient fermées (sinon le MSI remplacerait un exe ouvert, et le
/// Restart Manager pourrait fermer les autres fenêtres et leurs shells),
/// n'installe pas si une autre fenêtre l'a déjà fait (`exe` est déjà en
/// `version`), puis relance `exe` seulement si `relaunch`. `/passive`
/// montre une barre de progression et demande les droits
/// d'administrateur ; `MajorUpgrade` retire l'ancienne version.
pub fn msi_script(msi: &Path, exe: &Path, version: &str, relaunch: bool) -> String {
    let quote = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let literal = |p: &Path| quote(&p.display().to_string());
    let arg = |p: &Path| format!("'\"{}\"'", p.display().to_string().replace('\'', "''"));
    let process = exe
        .file_stem()
        .map_or_else(|| "shelling-unicorns".into(), |s| s.to_string_lossy());
    let start = if relaunch {
        format!("Start-Process -FilePath {}", literal(exe))
    } else {
        String::new()
    };
    format!(
        "while (Get-Process -Name {process} -ErrorAction SilentlyContinue) {{ Start-Sleep -Seconds 2 }}\n\
         $installed = (Get-Item -LiteralPath {exe}).VersionInfo.ProductVersion -eq {version}\n\
         if ($installed) {{ {start} }} else {{\n\
         $p = Start-Process -FilePath 'msiexec.exe' -ArgumentList '/i',{msi},'/passive' -Wait -PassThru\n\
         # 3010 : réussi, redémarrage de Windows demandé\n\
         if ($p.ExitCode -eq 0 -or $p.ExitCode -eq 3010) {{ {start} }}\n\
         }}\n",
        process = quote(&process),
        exe = literal(exe),
        version = quote(version),
        msi = arg(msi),
    )
}

/// `script` pour `powershell -EncodedCommand` : base64 de l'UTF-16LE.
pub fn encode_powershell_command(script: &str) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |acc, (i, &b)| acc | (u32::from(b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(TABLE[((n >> (18 - 6 * i)) & 0x3f) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rstest::rstest;

    /// L'échange des tests : un renommage, jamais `self_replace`.
    pub(crate) fn rename_swap(staged: &Path, exe: &Path) -> Result<(), UpdateError> {
        std::fs::rename(staged, exe).map_err(install_error)
    }

    fn failing_swap(_: &Path, _: &Path) -> Result<(), UpdateError> {
        Err(UpdateError::Install("échange refusé".into()))
    }

    /// Comme `self_replace` sous Windows qui échouerait après avoir
    /// déplacé l'exécutable : `exe` n'est plus là.
    fn swap_failing_after_moving(_: &Path, exe: &Path) -> Result<(), UpdateError> {
        std::fs::rename(exe, exe.with_extension("deplace")).map_err(install_error)?;
        Err(UpdateError::Install("copie ratée".into()))
    }

    #[test]
    fn program_files_veut_dire_une_installation_msi() {
        // Des chemins qui se lisent pareil sur tous les systèmes des tests.
        let pf = Some(OsString::from("/programs"));
        assert_eq!(
            kind_for_location(
                Some(Path::new("/programs/shellingUnicorns/a.exe")),
                pf.clone()
            ),
            InstallKind::Msi
        );
        assert_eq!(
            kind_for_location(Some(Path::new("/home/x/a.exe")), pf),
            InstallKind::ReplaceBinary
        );
        assert_eq!(kind_for_location(None, None), InstallKind::ReplaceBinary);
    }

    #[test]
    fn l_empreinte_doit_correspondre() {
        // SHA-256 de "abc".
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(verify_digest(b"abc", abc), Ok(()));
        assert_eq!(verify_digest(b"abc", &abc.to_uppercase()), Ok(()));
        assert!(matches!(
            verify_digest(b"abd", abc),
            Err(UpdateError::Refused(_))
        ));
        assert!(matches!(
            verify_digest(b"abc", ""),
            Err(UpdateError::Refused(_))
        ));
    }

    #[test]
    fn le_msi_est_pose_dans_son_propre_dossier() {
        let parent = tempfile::tempdir().expect("dossier");
        let msi = stage_msi("x.msi", b"msi", Some(parent.path())).expect("posé");
        assert_eq!(std::fs::read(&msi).expect("lu"), b"msi");
        let dir = msi.parent().expect("dossier");
        assert_ne!(dir, parent.path());
        assert!(dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with(STAGING_PREFIX)));
    }

    #[test]
    fn le_script_met_les_chemins_entre_guillemets() {
        let script = msi_script(
            Path::new(r"C:\Temp\it's\a.msi"),
            Path::new(r"C:\Program Files\d\shelling-unicorns.exe"),
            "0.1.1",
            true,
        );
        assert!(script.contains(r#"'"C:\Temp\it''s\a.msi"'"#), "{script}");
        assert!(
            script.contains(r"'C:\Program Files\d\shelling-unicorns.exe'"),
            "{script}"
        );
    }

    #[test]
    fn le_script_est_en_base64_utf16le() {
        // "a" s'écrit 61 00 en UTF-16LE.
        assert_eq!(encode_powershell_command("a"), "YQA=");
        assert_eq!(encode_powershell_command("ab"), "YQBiAA==");
    }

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
        assert!(
            script.contains("Get-Process -Name 'shelling-unicorns'"),
            "{script}"
        );
        assert!(
            script.contains("VersionInfo.ProductVersion -eq '0.1.1'"),
            "{script}"
        );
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
        assert!(
            script.contains("-eq 0 -or $p.ExitCode -eq 3010"),
            "{script}"
        );
        assert!(
            script.contains(&format!("Start-Process -FilePath '{EXE}'")),
            "{script}"
        );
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
        assert_eq!(
            state_path(exe),
            PathBuf::from("/opt/su/shelling-unicorns.update-state")
        );
        assert_eq!(
            lock_path(exe),
            PathBuf::from("/opt/su/shelling-unicorns.update-lock")
        );
    }

    fn fake_exe(dir: &Path) -> PathBuf {
        let exe = dir.join("shelling-unicorns.exe");
        std::fs::write(&exe, b"ancienne").expect("faux exe");
        exe
    }

    #[test]
    fn le_remplacement_garde_l_ancien_en_old() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = fake_exe(dir.path());
        replace_binary_with(b"nouvelle", &exe, rename_swap).expect("remplacé");
        assert_eq!(std::fs::read(&exe).expect("exe"), b"nouvelle");
        assert_eq!(std::fs::read(old_path(&exe)).expect("old"), b"ancienne");
    }

    #[test]
    fn un_echange_rate_ne_laisse_ni_old_ni_fichier_de_transit() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = fake_exe(dir.path());
        assert!(replace_binary_with(b"nouvelle", &exe, failing_swap).is_err());
        assert_eq!(std::fs::read(&exe).expect("exe"), b"ancienne");
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .expect("liste")
            .map(|e| e.expect("entrée").file_name())
            .collect();
        assert_eq!(names, vec![OsString::from("shelling-unicorns.exe")]);
    }

    #[test]
    fn un_echange_qui_laisse_l_exe_absent_le_remet() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = fake_exe(dir.path());
        assert!(replace_binary_with(b"nouvelle", &exe, swap_failing_after_moving).is_err());
        assert_eq!(std::fs::read(&exe).expect("exe remis"), b"ancienne");
        assert!(!old_path(&exe).exists());
    }

    #[test]
    fn le_retour_remet_l_ancien_et_retire_old() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = fake_exe(dir.path());
        replace_binary_with(b"nouvelle", &exe, rename_swap).expect("remplacé");
        restore_previous_with(&old_path(&exe), &exe, rename_swap).expect("remis");
        assert_eq!(std::fs::read(&exe).expect("exe"), b"ancienne");
        assert!(!old_path(&exe).exists());
    }

    #[test]
    fn le_verrou_est_exclusif_puis_rendu() {
        let dir = tempfile::tempdir().expect("dossier");
        let lock = lock_path(&dir.path().join("shelling-unicorns.exe"));
        let held = take_lock(&lock).expect("pris");
        assert_eq!(
            take_lock(&lock).map(|_| ()),
            Err(UpdateError::Install(
                "une autre fenêtre installe déjà".into()
            ))
        );
        drop(held);
        assert!(!lock.exists());
        assert!(take_lock(&lock).is_ok());
    }

    #[test]
    fn un_verrou_perime_est_repris() {
        let dir = tempfile::tempdir().expect("dossier");
        let lock = lock_path(&dir.path().join("shelling-unicorns.exe"));
        let file = std::fs::File::create(&lock).expect("verrou");
        file.set_modified(SystemTime::now() - Duration::from_secs(2 * 3_600))
            .expect("date");
        drop(file);
        let guard = take_lock(&lock).expect("repris");
        drop(guard);
        assert!(!lock.exists());
    }
}
