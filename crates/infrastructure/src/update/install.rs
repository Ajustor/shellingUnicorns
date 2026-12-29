//! Mettre en place un téléchargement vérifié : l'exécutable remplacé (effet
//! au prochain lancement), avec une copie `<exe>.old` pour revenir en
//! arrière, ou le `.msi` posé de côté puis lancé par `msiexec /passive` une
//! fois toutes les fenêtres fermées. Repris de dictatingUnicorns.
//!
//! Le chemin de l'exécutable est toujours passé en paramètre (capturé une
//! fois au lancement). Avant tout geste, une vérification [`Preflight`]
//! (dans l'app : `exe` est bien l'exécutable en cours, que `self_replace`
//! remplace) ; le dernier geste, l'échange des fichiers, passe par une
//! fonction [`Swap`] : `self_replace` dans l'app, un simple renommage dans
//! les tests (qui ne remplacent jamais leur propre exécutable).

use std::ffi::OsString;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use application::errors::UpdateError;
use sha2::{Digest, Sha256};

use super::manifest::InstallKind;

/// Le préfixe des fichiers et dossiers de transit.
pub const STAGING_PREFIX: &str = "shellingUnicorns-update";

/// Les `.msi` posés il y a plus longtemps sont effacés (au mieux).
const STAGING_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

pub(crate) fn install_error(e: impl std::fmt::Display) -> UpdateError {
    UpdateError::Install(e.to_string())
}

/// Met le fichier `staged` à la place de l'exécutable `exe`.
pub type Swap = fn(staged: &Path, exe: &Path) -> Result<(), UpdateError>;

/// Vérifie, avant tout geste, que l'on peut remplacer `exe`.
pub type Preflight = fn(exe: &Path) -> Result<(), UpdateError>;

/// L'échange de l'app : `self_replace`, qui remplace l'exécutable **en
/// cours** (il relit `current_exe()` lui-même et ignore `exe` : d'où
/// [`is_running_exe`] avant). Jamais appelé par un test.
pub fn self_replace_swap(staged: &Path, _exe: &Path) -> Result<(), UpdateError> {
    self_replace::self_replace(staged).map_err(install_error)
}

/// `exe` est-il le chemin de l'exécutable en cours ? `self_replace` relit
/// `current_exe()` et ignore `exe` : on refuse s'ils diffèrent. Sous
/// Linux, `current_exe()` ne se résout plus une fois le fichier remplacé
/// (« (deleted) ») : refusé aussi. Sous Windows, `current_exe()` rend le
/// chemin de lancement, qui reste valable même si une autre fenêtre a déjà
/// remplacé le fichier : la vérification porte sur le chemin, pas sur le
/// contenu du fichier.
pub fn is_running_exe(exe: &Path) -> Result<(), UpdateError> {
    let running = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .map_err(|e| install_error(format!("exécutable en cours introuvable : {e}")))?;
    let target = std::fs::canonicalize(exe).map_err(install_error)?;
    if running == target {
        Ok(())
    } else {
        Err(install_error(format!(
            "{} n'est pas l'exécutable en cours ({})",
            target.display(),
            running.display()
        )))
    }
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

/// Le verrou tenu par le processus de l'essai de `version`, jusqu'à la
/// fin de l'essai : un autre lancement sait ainsi qu'il n'a pas planté.
/// Propre à la version : une fenêtre d'un essai passé ne compte pas.
pub fn trial_path(exe: &Path, version: domain::update::Version) -> PathBuf {
    beside(exe, &format!(".update-trial-{version}"))
}

/// Une vraie erreur de verrou (pas « déjà tenu ») : journalisée en erreur,
/// une fois par processus.
pub(crate) fn report_lock_error(path: &Path, e: &std::io::Error) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static REPORTED: AtomicBool = AtomicBool::new(false);
    if !REPORTED.swap(true, Ordering::Relaxed) {
        log::error!("mises à jour : verrou {} impossible : {e}", path.display());
    }
}

/// Un verrou du système sur un fichier, rendu par le système à la
/// fermeture (sortie ou plantage du processus) : jamais périmé. Le fichier
/// reste (l'effacer pendant qu'un autre le verrouille ferait deux verrous).
#[derive(Debug)]
pub struct FileLock(#[allow(dead_code)] File);

/// Verrouille `path` (créé s'il manque) ; `None` s'il est déjà tenu.
pub fn try_lock_file(path: &Path) -> std::io::Result<Option<FileLock>> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(FileLock(file))),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

/// Prend le verrou du remplacement ; déjà tenu : une autre fenêtre
/// installe (ou revient en arrière).
pub fn take_lock(path: &Path) -> Result<FileLock, UpdateError> {
    match try_lock_file(path) {
        Ok(Some(lock)) => Ok(lock),
        Ok(None) => Err(UpdateError::Install(
            "une autre fenêtre installe déjà".into(),
        )),
        Err(e) => {
            report_lock_error(path, &e);
            Err(install_error(e))
        }
    }
}

/// Le chemin comparé sans la casse (Windows), résolu s'il existe.
fn normalized(path: &Path) -> PathBuf {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    PathBuf::from(path.to_string_lossy().to_lowercase())
}

/// Les installations MSI vivent dans Program Files : l'installeur doit
/// faire la mise à jour. Comparaison sans la casse, chemins résolus.
pub fn kind_for_location(exe: Option<&Path>, program_files: Option<OsString>) -> InstallKind {
    let in_program_files = exe
        .and_then(|exe| {
            let program_files = PathBuf::from(program_files?);
            Some(normalized(exe).starts_with(normalized(&program_files)))
        })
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

/// Efface (au mieux) les fichiers et dossiers de transit de `dir` plus
/// vieux que `max_age` : les `.msi` des mises à jour passées.
pub fn clean_old_staging(dir: &Path, max_age: Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with(STAGING_PREFIX) {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|at| SystemTime::now().duration_since(at).ok())
            .is_some_and(|age| age >= max_age);
        if !old {
            continue;
        }
        let path = entry.path();
        let removed = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        if let Err(e) = removed {
            log::debug!("mises à jour : {} non effacé : {e}", path.display());
        }
    }
}

/// Écrit le `.msi` dans un nouveau dossier privé qui survit à l'app, pour
/// que `msiexec` le lise après sa fermeture. `parent` : le dossier
/// temporaire du système si `None` (les anciens y sont effacés). `name`
/// est un nom fixe de l'app.
pub fn stage_msi(name: &str, bytes: &[u8], parent: Option<&Path>) -> Result<PathBuf, UpdateError> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(STAGING_PREFIX);
    let dir = match parent {
        Some(parent) => builder.tempdir_in(parent),
        None => {
            clean_old_staging(&std::env::temp_dir(), STAGING_MAX_AGE);
            builder.tempdir()
        }
    }
    .map_err(install_error)?;
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).map_err(install_error)?;
    let _kept = dir.keep();
    Ok(path)
}

/// Remplace `exe` par `bytes`, après `preflight` (refusé : rien n'est
/// touché). Les octets sont écrits à côté (même disque), `exe` est copié
/// de côté, puis l'échange :
/// - réussi : la copie devient `<exe>.old`, sauf si `keep_old` (un essai
///   est en cours : `.old` est la dernière version qui a marché, et le
///   reste) ;
/// - raté : `.old` n'est jamais touché ; si l'échange a laissé `exe`
///   absent (sous Windows, `self_replace` déplace l'exécutable avant de
///   copier le nouveau), la copie est remise à sa place.
pub fn replace_binary_with(
    bytes: &[u8],
    exe: &Path,
    keep_old: bool,
    swap: Swap,
    preflight: Preflight,
) -> Result<(), UpdateError> {
    use std::io::Write;

    preflight(exe)?;
    let dir = exe
        .parent()
        .ok_or_else(|| install_error("dossier de l'application introuvable"))?;
    // Les fichiers de transit oubliés (plantage pendant un remplacement) :
    // l'appelant tient le verrou du remplacement.
    clean_old_staging(dir, STAGING_MAX_AGE);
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
    let backup = tempfile::Builder::new()
        .prefix(STAGING_PREFIX)
        .tempfile_in(dir)
        .map_err(install_error)?
        .into_temp_path();
    // Permissions comprises sous Unix.
    std::fs::copy(exe, &backup).map_err(install_error)?;
    if let Err(e) = swap(&staged, exe) {
        if !exe.exists() {
            if let Err(restored) = backup.persist(exe) {
                log::error!(
                    "mises à jour : {} absent et non remis : {}",
                    exe.display(),
                    restored.error
                );
            }
        }
        return Err(e);
    }
    if keep_old {
        log::info!(
            "mises à jour : essai en cours, {} gardé",
            old_path(exe).display()
        );
    } else if let Err(e) = backup.persist(old_path(exe)) {
        // La mise à jour est faite ; seul le retour en arrière manquera.
        log::error!(
            "mises à jour : {} non écrit : {}",
            old_path(exe).display(),
            e.error
        );
    }
    Ok(())
}

/// Remplace l'exécutable en cours (`exe`, capturé au lancement).
pub fn replace_binary(bytes: &[u8], exe: &Path, keep_old: bool) -> Result<(), UpdateError> {
    replace_binary_with(bytes, exe, keep_old, self_replace_swap, is_running_exe)
}

/// Remet `old` à la place de `exe`, puis le retire. Si l'échange échoue
/// en laissant `exe` absent, `old` y est copié (et gardé) : il y a
/// toujours un exécutable.
pub fn restore_previous_with(
    old: &Path,
    exe: &Path,
    swap: Swap,
    preflight: Preflight,
) -> Result<(), UpdateError> {
    preflight(exe)?;
    if let Err(e) = swap(old, exe) {
        if !exe.exists() {
            if let Err(copied) = std::fs::copy(old, exe) {
                log::error!(
                    "mises à jour : {} absent et non remis : {copied}",
                    exe.display()
                );
            }
        }
        return Err(e);
    }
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
    restore_previous_with(old, exe, self_replace_swap, is_running_exe)
}

/// Ce que le script du `.msi` doit savoir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsiJob<'a> {
    pub msi: &'a Path,
    /// Le SHA-256 du manifeste signé : revérifié juste avant `msiexec`.
    pub sha256: &'a str,
    pub exe: &'a Path,
    pub version: &'a str,
    /// Le dossier temporaire de l'app (`std::env::temp_dir()`) : les
    /// marques y sont écrites.
    pub temp: &'a Path,
    /// Rouvrir l'app après (« Redémarrer maintenant »), quelle que soit
    /// l'issue de l'installation.
    pub relaunch: bool,
}

/// Lance le script du `.msi` (voir [`msi_script`]), détaché.
pub fn run_msi(job: &MsiJob<'_>) -> std::io::Result<()> {
    let mut cmd = std::process::Command::new(powershell_exe());
    cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden"])
        .arg("-EncodedCommand")
        .arg(encode_powershell_command(&msi_script(job)));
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

/// Le PowerShell qui installe le `.msi` :
/// 1. il attend que toutes les fenêtres de l'app de la session soient
///    fermées (même chemin, ou chemin illisible : une fenêtre élevée vue
///    d'un script qui ne l'est pas) : sinon le MSI remplacerait un exe
///    ouvert, et le Restart Manager pourrait fermer les autres fenêtres et
///    leurs shells ; il attend encore une fois le mutex pris ;
/// 2. un seul script à la fois par version (mutex de la session, abandonné
///    compris), et pas de second `msiexec` (ni de seconde demande UAC) dans
///    les 10 minutes qui suivent une tentative (marque dans le dossier
///    temporaire de l'app, touchée avant et après `msiexec`) : plusieurs
///    fenêtres posent chacune leur `.msi`, un seul s'installe ;
/// 3. le `.msi` est ouvert sans partage en écriture ni effacement, haché
///    depuis ce flux, et gardé ouvert pendant `msiexec` : le fichier a
///    attendu dans un dossier où l'utilisateur écrit, il ne peut plus être
///    échangé entre la vérification et l'installation. Faux : rien ne
///    s'installe ;
/// 4. `msiexec` par son chemin complet, `/passive` (barre de progression,
///    demande UAC ; `/quiet` échouerait sans élévation) ;
/// 5. le dossier du `.msi` est effacé, puis l'app est relancée si
///    `relaunch`, quelle que soit l'issue (UAC refusé : 1602).
pub fn msi_script(job: &MsiJob<'_>) -> String {
    let quote = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let literal = |p: &Path| quote(&p.display().to_string());
    // Découpé à la main : le chemin est un chemin Windows, et `Path` ne
    // reconnaît pas `\` comme séparateur ailleurs (les tests tournent sur
    // les trois systèmes).
    let exe_text = job.exe.display().to_string();
    let file = exe_text.rsplit(['\\', '/']).next().unwrap_or_default();
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    let process = if stem.is_empty() {
        "shelling-unicorns"
    } else {
        stem
    };
    let relaunch = if job.relaunch {
        "Start-Process -FilePath $exe\n"
    } else {
        ""
    };
    format!(
        "$exe = {exe}\n\
         $msi = {msi}\n\
         $temp = {temp}\n\
         $session = (Get-Process -Id $PID).SessionId\n\
         function Wait-Windows {{ while (Get-Process -Name {process} -ErrorAction SilentlyContinue | Where-Object {{ $_.SessionId -eq $session -and ($null -eq $_.Path -or $_.Path -eq $exe) }}) {{ Start-Sleep -Seconds 2 }} }}\n\
         Wait-Windows\n\
         $mutex = New-Object System.Threading.Mutex($false, {mutex})\n\
         try {{ [void]$mutex.WaitOne() }} catch [System.Threading.AbandonedMutexException] {{ }}\n\
         try {{\n\
         Wait-Windows\n\
         $tried = Join-Path $temp {tried}\n\
         $recent = (Test-Path -LiteralPath $tried) -and ((Get-Item -LiteralPath $tried).LastWriteTime -gt (Get-Date).AddMinutes(-10))\n\
         $stream = $null\n\
         try {{\n\
         $stream = [IO.File]::Open($msi, 'Open', 'Read', 'Read')\n\
         $hash = [BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash($stream)).Replace('-', '')\n\
         if (-not $recent -and $hash -eq {sha256}) {{\n\
         New-Item -ItemType File -Force -Path $tried | Out-Null\n\
         $p = Start-Process -FilePath \"$env:SystemRoot\\System32\\msiexec.exe\" -ArgumentList '/i',('\"' + $msi + '\"'),'/passive' -Wait -PassThru\n\
         New-Item -ItemType File -Force -Path $tried | Out-Null\n\
         }}\n\
         }} catch {{ }} finally {{ if ($null -ne $stream) {{ $stream.Dispose() }} }}\n\
         }} finally {{ $mutex.ReleaseMutex() }}\n\
         Remove-Item -LiteralPath (Split-Path -LiteralPath $msi) -Recurse -Force -ErrorAction SilentlyContinue\n\
         {relaunch}",
        exe = literal(job.exe),
        msi = literal(job.msi),
        temp = literal(job.temp),
        process = quote(process),
        mutex = quote(&format!("Local\\{STAGING_PREFIX}-{}", job.version)),
        tried = quote(&format!("{STAGING_PREFIX}-{}.tried", job.version)),
        sha256 = quote(job.sha256.trim()),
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

    /// L'échange des tests : un renommage, jamais `self_replace`.
    pub(crate) fn rename_swap(staged: &Path, exe: &Path) -> Result<(), UpdateError> {
        std::fs::rename(staged, exe).map_err(install_error)
    }

    /// La vérification des tests : tout faux exe est accepté.
    pub(crate) fn any_exe(_: &Path) -> Result<(), UpdateError> {
        Ok(())
    }

    fn refused_exe(_: &Path) -> Result<(), UpdateError> {
        Err(UpdateError::Install("pas l'exécutable en cours".into()))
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
            kind_for_location(Some(Path::new("/home/x/a.exe")), pf.clone()),
            InstallKind::ReplaceBinary
        );
        // Un dossier qui commence pareil n'est pas dedans.
        assert_eq!(
            kind_for_location(Some(Path::new("/programs2/a.exe")), pf),
            InstallKind::ReplaceBinary
        );
        assert_eq!(kind_for_location(None, None), InstallKind::ReplaceBinary);
    }

    #[test]
    fn program_files_se_compare_sans_la_casse() {
        assert_eq!(
            kind_for_location(
                Some(Path::new("/PROGRAMS/ShellingUnicorns/a.exe")),
                Some(OsString::from("/Programs"))
            ),
            InstallKind::Msi
        );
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
    fn les_anciens_fichiers_de_transit_sont_effaces() {
        let parent = tempfile::tempdir().expect("dossier");
        let staged = stage_msi("x.msi", b"msi", Some(parent.path())).expect("posé");
        std::fs::write(
            parent.path().join(format!("{STAGING_PREFIX}-0.1.1.tried")),
            b"",
        )
        .expect("marque");
        std::fs::write(parent.path().join("autre.txt"), b"").expect("autre");
        // Récents : gardés.
        clean_old_staging(parent.path(), Duration::from_secs(3_600));
        assert!(staged.exists());
        // Tous assez vieux : effacés, sauf ce qui n'est pas à nous.
        clean_old_staging(parent.path(), Duration::ZERO);
        let left: Vec<_> = std::fs::read_dir(parent.path())
            .expect("liste")
            .map(|e| e.expect("entrée").file_name())
            .collect();
        assert_eq!(left, vec![OsString::from("autre.txt")]);
    }

    const EXE: &str = r"C:\Program Files\shellingUnicorns\shelling-unicorns.exe";
    const SHA: &str = "ab12cd";

    fn job(relaunch: bool) -> String {
        msi_script(&MsiJob {
            msi: Path::new(r"C:\Temp\it's\a.msi"),
            sha256: SHA,
            exe: Path::new(EXE),
            version: "0.1.1",
            temp: Path::new(r"C:\Users\a\AppData\Local\Temp"),
            relaunch,
        })
    }

    #[test]
    fn le_script_met_les_chemins_entre_guillemets() {
        let script = job(true);
        assert!(script.contains(r"$msi = 'C:\Temp\it''s\a.msi'"), "{script}");
        assert!(script.contains(&format!("$exe = '{EXE}'")), "{script}");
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

    #[test]
    fn le_script_attend_les_fenetres_de_ce_chemin_et_de_cette_session() {
        let script = job(false);
        assert!(
            script.contains("Get-Process -Name 'shelling-unicorns'"),
            "{script}"
        );
        // Une fenêtre élevée, vue d'un script qui ne l'est pas, n'a pas de
        // chemin : elle compte aussi.
        assert!(
            script.contains(
                "$_.SessionId -eq $session -and ($null -eq $_.Path -or $_.Path -eq $exe)"
            ),
            "{script}"
        );
    }

    #[test]
    fn le_script_attend_encore_les_fenetres_une_fois_le_mutex_pris() {
        let script = job(false);
        let first = script.find("Wait-Windows\n");
        let mutex = script.find("$mutex.WaitOne()");
        let again = script.rfind("Wait-Windows\n");
        assert!(first.is_some() && mutex.is_some(), "{script}");
        assert!(first < mutex && mutex < again, "{script}");
        assert!(
            script.contains("catch [System.Threading.AbandonedMutexException]"),
            "{script}"
        );
    }

    /// Le `.msi` est ouvert sans partage en écriture ni effacement, haché
    /// depuis ce flux, et gardé ouvert pendant `msiexec` : il ne peut pas
    /// être échangé entre la vérification et l'installation.
    #[test]
    fn le_msi_reste_verrouille_de_la_verification_a_l_installation() {
        let script = job(false);
        let at = |needle: &str| {
            script
                .find(needle)
                .unwrap_or_else(|| panic!("{needle} absent : {script}"))
        };
        let open = at("[IO.File]::Open($msi, 'Open', 'Read', 'Read')");
        let hash = at("ComputeHash($stream)");
        let check = at("$hash -eq 'ab12cd'");
        let msiexec = at(r#""$env:SystemRoot\System32\msiexec.exe""#);
        let close = at("$stream.Dispose()");
        assert!(open < hash && hash < check && check < msiexec && msiexec < close);
        assert!(!script.contains("Get-FileHash"), "{script}");
        assert!(script.contains("'/passive'"), "{script}");
    }

    #[test]
    fn les_marques_sont_dans_le_dossier_temporaire_de_l_app_et_touchees_apres() {
        let script = job(false);
        assert!(
            script.contains(r"$temp = 'C:\Users\a\AppData\Local\Temp'"),
            "{script}"
        );
        assert!(!script.contains("$env:TEMP"), "{script}");
        assert_eq!(
            script
                .matches("New-Item -ItemType File -Force -Path $tried")
                .count(),
            2
        );
        let msiexec = script.find("msiexec.exe").unwrap_or(0);
        let touched = script
            .rfind("New-Item -ItemType File -Force -Path $tried")
            .unwrap_or(0);
        assert!(msiexec < touched, "{script}");
    }

    #[test]
    fn un_seul_script_par_version_lance_msiexec() {
        let script = job(false);
        assert!(
            script.contains(
                r"New-Object System.Threading.Mutex($false, 'Local\shellingUnicorns-update-0.1.1')"
            ),
            "{script}"
        );
        assert!(
            script.contains("'shellingUnicorns-update-0.1.1.tried'"),
            "{script}"
        );
        assert!(script.contains("-not $recent -and"), "{script}");
    }

    #[test]
    fn sans_relance_le_script_ne_rouvre_rien() {
        assert!(!job(false).contains("Start-Process -FilePath $exe"));
    }

    #[test]
    fn avec_relance_le_script_relance_quelle_que_soit_l_issue() {
        let script = job(true);
        // En dernier, hors de toute condition sur le code de msiexec.
        assert!(
            script.trim_end().ends_with("Start-Process -FilePath $exe"),
            "{script}"
        );
        assert!(!script.contains("ExitCode"), "{script}");
    }

    #[test]
    fn l_etat_et_les_verrous_sont_a_cote_de_l_exe() {
        let exe = Path::new("/opt/su/shelling-unicorns");
        assert_eq!(
            state_path(exe),
            PathBuf::from("/opt/su/shelling-unicorns.update-state")
        );
        assert_eq!(
            lock_path(exe),
            PathBuf::from("/opt/su/shelling-unicorns.update-lock")
        );
        assert_eq!(
            trial_path(
                exe,
                domain::update::Version {
                    major: 0,
                    minor: 1,
                    patch: 1
                }
            ),
            PathBuf::from("/opt/su/shelling-unicorns.update-trial-0.1.1")
        );
    }

    fn fake_exe(dir: &Path) -> PathBuf {
        let exe = dir.join("shelling-unicorns.exe");
        std::fs::write(&exe, b"ancienne").expect("faux exe");
        exe
    }

    fn names(dir: &Path) -> Vec<OsString> {
        let mut names: Vec<_> = std::fs::read_dir(dir)
            .expect("liste")
            .map(|e| e.expect("entrée").file_name())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn le_remplacement_garde_l_ancien_en_old() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = fake_exe(dir.path());
        replace_binary_with(b"nouvelle", &exe, false, rename_swap, any_exe).expect("remplacé");
        assert_eq!(std::fs::read(&exe).expect("exe"), b"nouvelle");
        assert_eq!(std::fs::read(old_path(&exe)).expect("old"), b"ancienne");
        assert_eq!(names(dir.path()).len(), 2, "pas de fichier de transit");
    }

    /// Correctif pendant un essai : `.old` est la dernière version qui a
    /// marché (0.1.0) ; installer 0.2.1 par-dessus la 0.2.0 en essai ne
    /// l'écrase pas.
    #[test]
    fn pendant_un_essai_old_reste_la_derniere_version_qui_a_marche() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = dir.path().join("shelling-unicorns.exe");
        std::fs::write(&exe, b"0.2.0").expect("exe");
        std::fs::write(old_path(&exe), b"0.1.0").expect("old");
        replace_binary_with(b"0.2.1", &exe, true, rename_swap, any_exe).expect("remplacé");
        assert_eq!(std::fs::read(&exe).expect("exe"), b"0.2.1");
        assert_eq!(std::fs::read(old_path(&exe)).expect("old"), b"0.1.0");
        assert_eq!(names(dir.path()).len(), 2, "pas de fichier de transit");
    }

    /// Un fichier de transit oublié (plantage pendant un remplacement)
    /// depuis plus d'un jour est effacé au remplacement suivant.
    #[test]
    fn le_remplacement_efface_les_fichiers_de_transit_oublies() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = fake_exe(dir.path());
        let orphan = dir.path().join(format!("{STAGING_PREFIX}abcd"));
        let file = File::create(&orphan).expect("orphelin");
        file.set_modified(SystemTime::now() - Duration::from_secs(2 * 24 * 3_600))
            .expect("date");
        drop(file);
        let recent = dir.path().join(format!("{STAGING_PREFIX}efgh"));
        std::fs::write(&recent, b"").expect("récent");
        replace_binary_with(b"nouvelle", &exe, false, rename_swap, any_exe).expect("remplacé");
        assert!(!orphan.exists(), "orphelin effacé");
        assert!(recent.exists(), "récent gardé");
    }

    #[test]
    fn un_echange_rate_ne_laisse_ni_old_ni_fichier_de_transit() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = fake_exe(dir.path());
        assert!(replace_binary_with(b"nouvelle", &exe, false, failing_swap, any_exe).is_err());
        assert_eq!(std::fs::read(&exe).expect("exe"), b"ancienne");
        assert_eq!(
            names(dir.path()),
            vec![OsString::from("shelling-unicorns.exe")]
        );
    }

    #[test]
    fn un_echange_rate_ne_touche_pas_a_un_old_existant() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = fake_exe(dir.path());
        std::fs::write(old_path(&exe), b"bonne").expect("old");
        assert!(replace_binary_with(b"nouvelle", &exe, false, failing_swap, any_exe).is_err());
        assert_eq!(std::fs::read(old_path(&exe)).expect("old"), b"bonne");
    }

    #[test]
    fn un_echange_qui_laisse_l_exe_absent_le_remet() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = fake_exe(dir.path());
        std::fs::write(old_path(&exe), b"bonne").expect("old");
        assert!(
            replace_binary_with(b"nouvelle", &exe, false, swap_failing_after_moving, any_exe)
                .is_err()
        );
        assert_eq!(std::fs::read(&exe).expect("exe remis"), b"ancienne");
        assert_eq!(std::fs::read(old_path(&exe)).expect("old"), b"bonne");
    }

    #[test]
    fn un_exe_qui_n_est_pas_celui_en_cours_n_est_pas_touche() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = fake_exe(dir.path());
        std::fs::write(old_path(&exe), b"bonne").expect("old");
        assert_eq!(
            replace_binary_with(b"nouvelle", &exe, false, rename_swap, refused_exe),
            Err(UpdateError::Install("pas l'exécutable en cours".into()))
        );
        assert_eq!(std::fs::read(&exe).expect("exe"), b"ancienne");
        assert_eq!(std::fs::read(old_path(&exe)).expect("old"), b"bonne");
        assert_eq!(names(dir.path()).len(), 2);
    }

    #[test]
    fn l_exe_de_test_n_est_pas_un_faux_exe() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = fake_exe(dir.path());
        assert!(is_running_exe(&exe).is_err());
        assert!(is_running_exe(&dir.path().join("absent")).is_err());
    }

    #[test]
    fn le_retour_remet_l_ancien_et_retire_old() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = fake_exe(dir.path());
        replace_binary_with(b"nouvelle", &exe, false, rename_swap, any_exe).expect("remplacé");
        restore_previous_with(&old_path(&exe), &exe, rename_swap, any_exe).expect("remis");
        assert_eq!(std::fs::read(&exe).expect("exe"), b"ancienne");
        assert!(!old_path(&exe).exists());
    }

    #[test]
    fn un_retour_qui_laisse_l_exe_absent_remet_old_et_le_garde() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = dir.path().join("shelling-unicorns.exe");
        std::fs::write(&exe, b"plantee").expect("exe");
        std::fs::write(old_path(&exe), b"bonne").expect("old");
        assert!(
            restore_previous_with(&old_path(&exe), &exe, swap_failing_after_moving, any_exe)
                .is_err()
        );
        assert_eq!(std::fs::read(&exe).expect("exe"), b"bonne");
        assert_eq!(std::fs::read(old_path(&exe)).expect("old gardé"), b"bonne");
    }

    #[test]
    fn un_retour_refuse_ne_touche_a_rien() {
        let dir = tempfile::tempdir().expect("dossier");
        let exe = fake_exe(dir.path());
        std::fs::write(old_path(&exe), b"bonne").expect("old");
        assert!(restore_previous_with(&old_path(&exe), &exe, rename_swap, refused_exe).is_err());
        assert_eq!(std::fs::read(&exe).expect("exe"), b"ancienne");
        assert_eq!(std::fs::read(old_path(&exe)).expect("old"), b"bonne");
    }

    #[test]
    fn le_verrou_du_systeme_est_exclusif_puis_rendu() {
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
        // Rendu à la fermeture du fichier (comme à la mort du processus) :
        // aucun verrou périmé à reprendre.
        assert!(take_lock(&lock).is_ok());
    }
}
