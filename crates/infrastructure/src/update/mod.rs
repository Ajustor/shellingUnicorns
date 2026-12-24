//! `Updates` par le site des versions : `latest.json` et les fichiers
//! publiés sur GitHub Pages par le workflow de release. Repris de
//! dictatingUnicorns, adapté au port de shellingUnicorns et à plusieurs
//! fenêtres (chacune son processus et son fil).
//!
//! Le réseau passe par [`Fetch`] et l'échange de l'exécutable par
//! [`install::Swap`] : les tests de bout en bout s'en passent (aucun
//! réseau, jamais leur propre exécutable remplacé).

pub mod install;
pub mod manifest;
pub mod state;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use application::errors::UpdateError;
use application::ports::{Applied, Downloaded, Release, Updates};
use domain::update::{may_replace, Trial, Version};

use install::{install_kind, stage_msi, take_lock, verify_digest, MsiJob, Preflight, Swap};
use manifest::{Asset, InstallKind, UPDATE_PUBLIC_KEY};
use state::UpdateState;

/// Où le workflow de release publie le manifeste.
pub const MANIFEST_URL: &str = "https://ajustor.github.io/shellingUnicorns/latest.json";

/// La page de téléchargement (une version seulement annoncée).
pub const SITE_URL: &str = "https://ajustor.github.io/shellingUnicorns/";

/// Remplace [`MANIFEST_URL`] (pour essayer contre un site local) ; la
/// signature est vérifiée tout de même.
pub const MANIFEST_URL_VARIABLE: &str = "SHELLING_UNICORNS_UPDATE_URL";

/// Garde contre un téléchargement sans fin.
const MAX_ASSET_BYTES: u64 = 256 * 1024 * 1024;

/// Un manifeste est petit : au-delà, il est refusé.
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

/// Le réseau : le corps de la réponse à `url`, à lire par l'appelant (qui
/// en borne la taille lui-même).
pub trait Fetch: Send {
    fn get(&self, url: &str, timeout: Duration) -> Result<Box<dyn Read + Send>, UpdateError>;
}

/// HTTPS par `ureq`, avec les certificats du système (proxys d'entreprise).
struct UreqFetch {
    user_agent: String,
}

impl Fetch for UreqFetch {
    fn get(&self, url: &str, timeout: Duration) -> Result<Box<dyn Read + Send>, UpdateError> {
        let agent = ureq::Agent::config_builder()
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(timeout))
            .build()
            .new_agent();
        let response = agent
            .get(url)
            .header("User-Agent", &self.user_agent)
            .call()
            .map_err(|e| UpdateError::Network(e.to_string()))?;
        Ok(Box::new(response.into_body().into_reader()))
    }
}

/// Lit au plus `max` octets de `reader` ; au-delà, refusé.
fn read_capped(mut reader: impl Read, max: u64, what: &str) -> Result<Vec<u8>, UpdateError> {
    let mut bytes = Vec::new();
    reader
        .by_ref()
        .take(max.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| UpdateError::Network(e.to_string()))?;
    if bytes.len() as u64 > max {
        return Err(UpdateError::Refused(format!(
            "{what} trop gros (plus de {max} octets)"
        )));
    }
    Ok(bytes)
}

/// Tenu pendant une installation ; l'app le ferme en sortant : elle
/// attend la fin d'un remplacement en cours (sous Windows, l'exécutable
/// est absent un instant), et aucun ne commence ensuite.
#[derive(Debug, Clone, Default)]
pub struct InstallGate(Arc<Mutex<bool>>);

impl InstallGate {
    /// Le passage, s'il est encore ouvert (tenu jusqu'à la fin de
    /// l'installation).
    fn enter(&self) -> Result<std::sync::MutexGuard<'_, bool>, UpdateError> {
        let closing = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if *closing {
            return Err(UpdateError::Install(
                "l'app se ferme : rien n'est installé".into(),
            ));
        }
        Ok(closing)
    }

    /// Attend la fin d'une installation en cours puis ferme le passage pour
    /// la vie du processus (à la sortie de l'app).
    pub fn wait(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = true;
    }
}

/// Le `.msi` à lancer quand l'app se ferme, partagé avec l'app.
#[derive(Debug, Clone, Default)]
pub struct PendingMsi(Arc<Mutex<Option<StagedMsi>>>);

#[derive(Debug, Clone)]
struct StagedMsi {
    msi: PathBuf,
    sha256: String,
    exe: PathBuf,
    version: Version,
}

impl PendingMsi {
    fn set(&self, staged: StagedMsi) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(staged);
    }

    /// Un installeur attend-il la fermeture ?
    pub fn is_waiting(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// Lance l'installeur s'il y en a un (une seule fois) ; à appeler en
    /// sortant. `relaunch` : rouvrir l'app après (« Redémarrer
    /// maintenant »), jamais après une simple fermeture.
    pub fn run_on_quit(&self, relaunch: bool) {
        let staged = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(s) = staged {
            log::info!("mise à jour : {}", s.msi.display());
            let version = s.version.to_string();
            let temp = std::env::temp_dir();
            let job = MsiJob {
                msi: &s.msi,
                sha256: &s.sha256,
                exe: &s.exe,
                version: &version,
                temp: &temp,
                relaunch,
            };
            if let Err(e) = install::run_msi(&job) {
                log::error!("l'installeur n'a pas démarré : {e}");
            }
        }
    }
}

pub struct PagesUpdates {
    manifest_url: String,
    current: Version,
    kind: InstallKind,
    /// L'exécutable, capturé une fois au lancement.
    exe: PathBuf,
    state: UpdateState,
    pending: PendingMsi,
    gate: InstallGate,
    public_key: String,
    max_asset_bytes: u64,
    fetch: Box<dyn Fetch>,
    swap: Swap,
    preflight: Preflight,
    /// Le fichier de la version trouvée par `latest`.
    asset: Option<(Version, Asset)>,
    /// Les octets vérifiés par `download`, leur version et leur SHA-256.
    downloaded: Option<(Version, Vec<u8>, String)>,
}

impl PagesUpdates {
    /// `current` : la version de ce binaire ; `exe` : son chemin, capturé
    /// une fois au lancement. La clé publique est celle du binaire.
    /// `gate` est tenu pendant le remplacement.
    pub fn new(current: Version, exe: PathBuf, pending: PendingMsi, gate: InstallGate) -> Self {
        let kind = install_kind(&exe);
        let mut updates = Self::with_parts(
            current,
            exe,
            pending,
            kind,
            UPDATE_PUBLIC_KEY,
            Box::new(UreqFetch {
                user_agent: format!("shellingUnicorns/{current}"),
            }),
            install::self_replace_swap,
        );
        updates.gate = gate;
        updates.preflight = install::is_running_exe;
        updates
    }

    fn with_parts(
        current: Version,
        exe: PathBuf,
        pending: PendingMsi,
        kind: InstallKind,
        public_key: &str,
        fetch: Box<dyn Fetch>,
        swap: Swap,
    ) -> Self {
        Self {
            manifest_url: std::env::var(MANIFEST_URL_VARIABLE)
                .unwrap_or_else(|_| MANIFEST_URL.to_string()),
            current,
            kind,
            state: UpdateState::for_exe(&exe),
            exe,
            pending,
            gate: InstallGate::default(),
            public_key: public_key.to_string(),
            max_asset_bytes: MAX_ASSET_BYTES,
            fetch,
            swap,
            preflight: |_| Ok(()),
            asset: None,
            downloaded: None,
        }
    }

    pub fn exe(&self) -> &Path {
        &self.exe
    }

    fn replace(&self, version: Version, bytes: &[u8]) -> Result<Applied, UpdateError> {
        // La sortie de l'app attend la fin du remplacement et de l'état.
        let _gate = self.gate.enter()?;
        let _lock = take_lock(&install::lock_path(&self.exe))?;
        let trial = self.state.read();
        if !may_replace(trial, version) {
            log::info!("mises à jour : {version} non installée (état : {trial:?})");
            return Ok(Applied::NextLaunch);
        }
        // Un essai en cours : `.old` est la dernière version qui a marché.
        let keep_old = matches!(trial, Some(Trial::Pending(_) | Trial::Started(..)))
            && install::old_path(&self.exe).is_file();
        install::replace_binary_with(bytes, &self.exe, keep_old, self.swap, self.preflight)?;
        // La mise à jour est faite ; sans l'état, pas de retour au `.old`
        // si elle plante.
        if let Err(e) = self.state.write(Trial::Pending(version)) {
            log::error!("mises à jour : {version} installée mais état non écrit : {e}");
        }
        Ok(Applied::NextLaunch)
    }
}

impl Updates for PagesUpdates {
    fn latest(&mut self) -> Result<Option<Release>, UpdateError> {
        self.asset = None;
        self.downloaded = None;
        let reader = self
            .fetch
            .get(&self.manifest_url, Duration::from_secs(30))?;
        let bytes = read_capped(reader, MAX_MANIFEST_BYTES, "manifeste")?;
        let text = String::from_utf8(bytes)
            .map_err(|_| UpdateError::Refused("manifeste illisible (UTF-8)".into()))?;
        let found = manifest::select(&text, &self.public_key, self.current, self.kind)?;
        Ok(found.map(|(version, notes, asset)| {
            self.asset = Some((version, asset));
            Release { version, notes }
        }))
    }

    fn download(&mut self, release: &Release) -> Result<Downloaded, UpdateError> {
        let asset = match &self.asset {
            Some((version, asset)) if *version == release.version => asset.clone(),
            _ => {
                return Err(UpdateError::Install(format!(
                    "{} : rien à télécharger",
                    release.version
                )))
            }
        };
        let reader = self.fetch.get(&asset.url, Duration::from_secs(10 * 60))?;
        let bytes = read_capped(reader, self.max_asset_bytes, &asset.name)?;
        verify_digest(&bytes, &asset.sha256)?;
        self.downloaded = Some((release.version, bytes, asset.sha256.trim().to_string()));
        Ok(Downloaded::new(release.clone()))
    }

    fn install(&mut self, downloaded: Downloaded) -> Result<Applied, UpdateError> {
        let version = downloaded.release().version;
        let (bytes, sha256) = match self.downloaded.take() {
            Some((v, bytes, sha256)) if v == version => (bytes, sha256),
            _ => {
                return Err(UpdateError::Install(format!(
                    "{version} : rien de téléchargé"
                )))
            }
        };
        match self.kind {
            InstallKind::ReplaceBinary => self.replace(version, &bytes),
            InstallKind::Msi => {
                let _gate = self.gate.enter()?;
                let name = manifest::asset_name(InstallKind::Msi).unwrap_or("setup.msi");
                let msi = stage_msi(name, &bytes, None)?;
                self.pending.set(StagedMsi {
                    msi,
                    sha256,
                    exe: self.exe.clone(),
                    version,
                });
                Ok(Applied::OnQuit)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use application::use_cases::check_for_update::{CheckForUpdate, UpdateOutcome};
    use domain::update::UpdatePolicy;
    use install::tests::rename_swap;
    use install::{lock_path, old_path, state_path};
    use manifest::tests::{sign_json, test_public_key_hex};
    use manifest::PLACEHOLDER_KEY;
    use sha2::{Digest, Sha256};
    use std::collections::HashMap;

    const MANIFEST: &str = "https://test/latest.json";
    const NEW_EXE: &[u8] = b"nouvelle version de l'exe";
    const OLD_EXE: &[u8] = b"ancienne version";

    const V010: Version = Version {
        major: 0,
        minor: 1,
        patch: 0,
    };
    const V020: Version = Version {
        major: 0,
        minor: 2,
        patch: 0,
    };

    /// Le réseau des tests : des réponses fixes, par URL.
    struct FakeFetch(HashMap<String, Vec<u8>>);

    impl Fetch for FakeFetch {
        fn get(&self, url: &str, _: Duration) -> Result<Box<dyn Read + Send>, UpdateError> {
            self.0
                .get(url)
                .map(|b| Box::new(std::io::Cursor::new(b.clone())) as Box<dyn Read + Send>)
                .ok_or_else(|| UpdateError::Network(format!("{url} : introuvable")))
        }
    }

    fn sha(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn manifest(version: &str, name: &str, sha256: &str) -> String {
        format!(
            r#"{{"version":"{version}","notes":"Nouveautés","page_url":"https://p/","assets":[
              {{"name":"shellingUnicorns-setup.msi","url":"https://p/a.msi","sha256":"aa"}},
              {{"name":"{name}","url":"https://p/exe","sha256":"{sha256}"}}]}}"#
        )
    }

    struct Setup {
        _dir: tempfile::TempDir,
        exe: PathBuf,
        updates: PagesUpdates,
    }

    /// Un faux exe dans un dossier temporaire, un manifeste servi et le
    /// fichier de l'exe servi ; `None` sur une cible sans binaire publié.
    fn setup(manifest_text: String, key: &str, served: &[u8]) -> Option<Setup> {
        manifest::asset_name(InstallKind::ReplaceBinary)?;
        let dir = tempfile::tempdir().expect("dossier");
        let exe = dir.path().join("shelling-unicorns.exe");
        std::fs::write(&exe, OLD_EXE).expect("faux exe");
        let fetch = FakeFetch(HashMap::from([
            (MANIFEST.to_string(), manifest_text.into_bytes()),
            ("https://p/exe".to_string(), served.to_vec()),
        ]));
        let mut updates = PagesUpdates::with_parts(
            V010,
            exe.clone(),
            PendingMsi::default(),
            InstallKind::ReplaceBinary,
            key,
            Box::new(fetch),
            rename_swap,
        );
        updates.manifest_url = MANIFEST.to_string();
        Some(Setup {
            _dir: dir,
            exe,
            updates,
        })
    }

    fn signed(version: &str, sha256: &str) -> Option<String> {
        let name = manifest::asset_name(InstallKind::ReplaceBinary)?;
        Some(sign_json(&manifest(version, name, sha256)))
    }

    fn check(updates: &mut PagesUpdates) -> Result<UpdateOutcome, UpdateError> {
        CheckForUpdate {
            updates,
            policy: UpdatePolicy::Automatic,
            current: V010,
        }
        .execute()
    }

    /// Le verrou du remplacement est libre (rendu, ou jamais pris).
    fn lock_free(exe: &Path) -> bool {
        take_lock(&lock_path(exe)).is_ok()
    }

    /// Rien n'a bougé : l'exe intact, ni `.old`, ni état, verrou libre.
    fn untouched(exe: &Path) {
        assert_eq!(std::fs::read(exe).expect("exe"), OLD_EXE);
        assert!(!old_path(exe).exists(), ".old");
        assert!(!state_path(exe).exists(), "état");
        assert!(lock_free(exe), "verrou");
    }

    #[test]
    fn de_bout_en_bout_le_faux_exe_est_remplace_et_l_essai_note() {
        let Some(text) = signed("0.2.0", &sha(NEW_EXE)) else {
            return;
        };
        let Some(mut s) = setup(text, &test_public_key_hex(), NEW_EXE) else {
            return;
        };
        let outcome = check(&mut s.updates).expect("installée");
        assert_eq!(
            outcome,
            UpdateOutcome::Installed(
                Release {
                    version: V020,
                    notes: "Nouveautés".into()
                },
                Applied::NextLaunch
            )
        );
        assert_eq!(std::fs::read(&s.exe).expect("exe"), NEW_EXE);
        assert_eq!(std::fs::read(old_path(&s.exe)).expect("old"), OLD_EXE);
        assert_eq!(
            std::fs::read_to_string(state_path(&s.exe)).expect("état"),
            "pending 0.2.0\n"
        );
        assert!(lock_free(&s.exe), "verrou rendu");
    }

    #[test]
    fn une_signature_fausse_ne_remplace_rien() {
        let Some(text) = signed("0.2.0", &sha(NEW_EXE)) else {
            return;
        };
        let tampered = text.replace("https://p/exe", "https://p/exe?autre");
        let Some(mut s) = setup(tampered, &test_public_key_hex(), NEW_EXE) else {
            return;
        };
        assert_eq!(
            check(&mut s.updates),
            Err(UpdateError::Refused("signature fausse".into()))
        );
        untouched(&s.exe);
    }

    #[test]
    fn le_bouche_trou_ne_remplace_rien() {
        let Some(text) = signed("0.2.0", &sha(NEW_EXE)) else {
            return;
        };
        let Some(mut s) = setup(text, PLACEHOLDER_KEY, NEW_EXE) else {
            return;
        };
        assert_eq!(
            check(&mut s.updates),
            Err(UpdateError::Refused("signature illisible".into()))
        );
        untouched(&s.exe);
    }

    #[test]
    fn un_sha256_faux_ne_remplace_rien() {
        let Some(text) = signed("0.2.0", &sha(b"autre chose")) else {
            return;
        };
        let Some(mut s) = setup(text, &test_public_key_hex(), NEW_EXE) else {
            return;
        };
        assert!(matches!(
            check(&mut s.updates),
            Err(UpdateError::Refused(why)) if why.starts_with("empreinte SHA-256 fausse")
        ));
        untouched(&s.exe);
    }

    #[test]
    fn un_fichier_trop_gros_ne_remplace_rien() {
        let Some(text) = signed("0.2.0", &sha(NEW_EXE)) else {
            return;
        };
        let Some(mut s) = setup(text, &test_public_key_hex(), NEW_EXE) else {
            return;
        };
        s.updates.max_asset_bytes = 4;
        assert!(matches!(
            check(&mut s.updates),
            Err(UpdateError::Refused(why)) if why.contains("trop gros")
        ));
        untouched(&s.exe);
    }

    #[test]
    fn une_version_egale_ou_plus_ancienne_ne_remplace_rien() {
        for version in ["0.1.0", "0.0.9"] {
            let Some(text) = signed(version, &sha(NEW_EXE)) else {
                return;
            };
            let Some(mut s) = setup(text, &test_public_key_hex(), NEW_EXE) else {
                return;
            };
            assert_eq!(check(&mut s.updates), Ok(UpdateOutcome::UpToDate));
            untouched(&s.exe);
        }
    }

    #[test]
    fn un_verrou_tenu_par_une_autre_fenetre_ne_remplace_rien() {
        let Some(text) = signed("0.2.0", &sha(NEW_EXE)) else {
            return;
        };
        let Some(mut s) = setup(text, &test_public_key_hex(), NEW_EXE) else {
            return;
        };
        // L'autre fenêtre tient le verrou du système.
        let held = take_lock(&lock_path(&s.exe)).expect("verrou");
        assert_eq!(
            check(&mut s.updates),
            Err(UpdateError::Install(
                "une autre fenêtre installe déjà".into()
            ))
        );
        assert_eq!(std::fs::read(&s.exe).expect("exe"), OLD_EXE);
        assert!(!old_path(&s.exe).exists());
        drop(held);
    }

    #[test]
    fn l_app_qui_se_ferme_n_installe_plus_rien() {
        let Some(text) = signed("0.2.0", &sha(NEW_EXE)) else {
            return;
        };
        let Some(mut s) = setup(text, &test_public_key_hex(), NEW_EXE) else {
            return;
        };
        s.updates.gate.wait();
        assert_eq!(
            check(&mut s.updates),
            Err(UpdateError::Install(
                "l'app se ferme : rien n'est installé".into()
            ))
        );
        untouched(&s.exe);
    }

    /// Une 0.1.5 attend son premier lancement (autre fenêtre) ; `.old` est
    /// la dernière version qui a marché et le reste après la 0.2.0.
    #[test]
    fn un_correctif_pendant_un_essai_garde_le_bon_old() {
        let Some(text) = signed("0.2.0", &sha(NEW_EXE)) else {
            return;
        };
        let Some(mut s) = setup(text, &test_public_key_hex(), NEW_EXE) else {
            return;
        };
        std::fs::write(old_path(&s.exe), b"derniere qui a marche").expect("old");
        std::fs::write(state_path(&s.exe), "pending 0.1.5\n").expect("état");
        assert!(matches!(
            check(&mut s.updates),
            Ok(UpdateOutcome::Installed(_, Applied::NextLaunch))
        ));
        assert_eq!(std::fs::read(&s.exe).expect("exe"), NEW_EXE);
        assert_eq!(
            std::fs::read(old_path(&s.exe)).expect("old"),
            b"derniere qui a marche"
        );
        assert_eq!(
            std::fs::read_to_string(state_path(&s.exe)).expect("état"),
            "pending 0.2.0\n"
        );
    }

    #[test]
    fn la_version_qui_a_plante_n_est_pas_reinstallee() {
        let Some(text) = signed("0.2.0", &sha(NEW_EXE)) else {
            return;
        };
        let Some(mut s) = setup(text, &test_public_key_hex(), NEW_EXE) else {
            return;
        };
        std::fs::write(state_path(&s.exe), "rolled-back 0.2.0\n").expect("état");
        assert!(check(&mut s.updates).is_ok());
        assert_eq!(std::fs::read(&s.exe).expect("exe"), OLD_EXE);
        assert!(!old_path(&s.exe).exists());
    }

    #[test]
    fn deja_installee_par_une_autre_fenetre_rien_n_est_remplace() {
        let Some(text) = signed("0.2.0", &sha(NEW_EXE)) else {
            return;
        };
        let Some(mut s) = setup(text, &test_public_key_hex(), NEW_EXE) else {
            return;
        };
        // Une autre fenêtre a installé la 0.2.0 ; son `.old` est la vraie
        // ancienne version et ne doit pas être écrasé.
        std::fs::write(old_path(&s.exe), b"vraie ancienne").expect("old");
        std::fs::write(state_path(&s.exe), "pending 0.2.0\n").expect("état");
        assert!(matches!(
            check(&mut s.updates),
            Ok(UpdateOutcome::Installed(_, Applied::NextLaunch))
        ));
        assert_eq!(std::fs::read(&s.exe).expect("exe"), OLD_EXE);
        assert_eq!(
            std::fs::read(old_path(&s.exe)).expect("old"),
            b"vraie ancienne"
        );
        assert!(lock_free(&s.exe), "verrou rendu");
    }

    #[test]
    fn un_echange_rate_rend_le_verrou_et_n_ecrit_pas_d_etat() {
        let Some(text) = signed("0.2.0", &sha(NEW_EXE)) else {
            return;
        };
        let Some(mut s) = setup(text, &test_public_key_hex(), NEW_EXE) else {
            return;
        };
        s.updates.swap = |_, _| Err(UpdateError::Install("échange refusé".into()));
        assert_eq!(
            check(&mut s.updates),
            Err(UpdateError::Install("échange refusé".into()))
        );
        untouched(&s.exe);
    }

    #[test]
    fn installer_sans_telechargement_ou_d_une_autre_version_est_refuse() {
        let Some(text) = signed("0.2.0", &sha(NEW_EXE)) else {
            return;
        };
        let Some(mut s) = setup(text, &test_public_key_hex(), NEW_EXE) else {
            return;
        };
        let release = s.updates.latest().expect("lu").expect("plus récente");
        let other = Release {
            version: Version {
                major: 0,
                minor: 3,
                patch: 0,
            },
            notes: String::new(),
        };
        assert!(matches!(
            s.updates.download(&other),
            Err(UpdateError::Install(_))
        ));
        let token = s.updates.download(&release).expect("téléchargée");
        assert!(matches!(
            s.updates.install(Downloaded::new(other)),
            Err(UpdateError::Install(_))
        ));
        // Le jeton refusé a vidé les octets : rien n'est installé.
        assert!(matches!(
            s.updates.install(token),
            Err(UpdateError::Install(_))
        ));
        untouched(&s.exe);
    }

    #[test]
    fn un_manifeste_trop_gros_est_refuse() {
        let big = format!("{{\"version\":\"{}\"}}", "9".repeat(2 * 1024 * 1024));
        let Some(mut s) = setup(big, &test_public_key_hex(), NEW_EXE) else {
            return;
        };
        assert!(matches!(
            s.updates.latest(),
            Err(UpdateError::Refused(why)) if why.contains("trop gros")
        ));
    }

    #[test]
    fn rien_en_attente_ne_lance_aucun_installeur() {
        let pending = PendingMsi::default();
        assert!(!pending.is_waiting());
        pending.run_on_quit(false);
        assert!(!pending.is_waiting());
    }
}
