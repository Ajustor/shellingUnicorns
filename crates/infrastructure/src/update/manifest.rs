//! `latest.json`, publié sur GitHub Pages par le workflow de release : lu,
//! sa signature vérifiée, puis le fichier de cette installation choisi.
//!
//! Le SHA-256 du fichier vient du manifeste : seul, il ne garde que d'un
//! téléchargement abîmé (qui pourrait changer le manifeste changerait les
//! deux). Le workflow signe donc le manifeste (Ed25519, clé dans le secret
//! `UPDATE_SIGNING_KEY`, `scripts/sign-manifest.py`) et rien n'en est utilisé
//! avant que la signature ne se vérifie avec la clé publique intégrée.
//!
//! La charge signée est canonique, chaque champ écrit
//! `<longueur en octets>:<octets UTF-8>\n` après un en-tête fixe :
//!
//! ```text
//! update-manifest-v1\n
//! version, page_url, notes, <nombre de fichiers>,
//! puis pour chaque fichier, dans l'ordre : name, url, sha256
//! ```
//!
//! Tous les champs lus par l'app sont dans la charge signée. Repris de
//! dictatingUnicorns : garder la charge en accord avec
//! `scripts/sign-manifest.py`.

use std::fmt::Write as _;

use application::errors::UpdateError;
use aws_lc_rs::signature::{UnparsedPublicKey, ED25519};
use domain::update::Version;
use serde::Deserialize;

/// La moitié publique de la clé de release, en hexadécimal (Ed25519, 32
/// octets), ou [`PLACEHOLDER_KEY`] tant qu'elle n'est pas fournie.
pub const UPDATE_PUBLIC_KEY: &str = include_str!("../../update-signing-key.pub");

/// Le contenu de `update-signing-key.pub` avant la vraie clé : aucun
/// manifeste ne se vérifie avec (fermé par défaut).
pub const PLACEHOLDER_KEY: &str = "CLE-PUBLIQUE-A-FOURNIR";

const HEADER: &str = "update-manifest-v1\n";

#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    pub page_url: String,
    #[serde(default)]
    pub assets: Vec<Asset>,
    /// La signature Ed25519 des champs ci-dessus, en hexadécimal.
    #[serde(default)]
    pub signature: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Asset {
    pub name: String,
    pub url: String,
    /// Le SHA-256 du fichier, en hexadécimal.
    pub sha256: String,
}

/// Comment cette copie de l'app est installée, donc mise à jour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallKind {
    /// L'exécutable est remplacé (copie portable).
    ReplaceBinary,
    /// Le `.msi` s'exécute une fois l'app fermée (installée dans Program
    /// Files, où l'utilisateur ne peut pas écrire).
    Msi,
}

/// Le fichier de `kind` pour cette plateforme, s'il est construit. C'est
/// ce nom fixe qui choisit le fichier du manifeste : aucun nom venu du
/// manifeste ne sert à bâtir un chemin local.
pub fn asset_name(kind: InstallKind) -> Option<&'static str> {
    match kind {
        InstallKind::Msi => Some("shellingUnicorns-setup.msi"),
        InstallKind::ReplaceBinary => {
            if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
                Some("shellingUnicorns-windows-x64.exe")
            } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
                Some("shellingUnicorns-linux-x64")
            } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
                Some("shellingUnicorns-macos-arm64")
            } else {
                None
            }
        }
    }
}

fn push_field(out: &mut String, value: &str) {
    let _ = writeln!(out, "{}:{value}", value.len());
}

/// Les octets que le workflow de release signe.
pub fn signed_payload(m: &Manifest) -> String {
    let mut out = String::from(HEADER);
    push_field(&mut out, &m.version);
    push_field(&mut out, &m.page_url);
    push_field(&mut out, &m.notes);
    push_field(&mut out, &m.assets.len().to_string());
    for a in &m.assets {
        push_field(&mut out, &a.name);
        push_field(&mut out, &a.url);
        push_field(&mut out, &a.sha256);
    }
    out
}

pub(crate) fn decode_hex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim().as_bytes();
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let nibble = |c: u8| (c as char).to_digit(16).and_then(|d| u8::try_from(d).ok());
    s.chunks(2)
        .map(|pair| match pair {
            [high, low] => Some((nibble(*high)? << 4) | nibble(*low)?),
            _ => None,
        })
        .collect()
}

/// Ce binaire porte-t-il une vraie clé publique (32 octets) ? Sinon (le
/// bouche-trou), aucune mise à jour n'est possible : on ne demande rien.
pub fn has_release_key() -> bool {
    decode_hex(UPDATE_PUBLIC_KEY).is_some_and(|k| k.len() == 32)
}

fn refused(why: &str) -> UpdateError {
    UpdateError::Refused(why.to_string())
}

/// Vérifie `m.signature` avec `public_key_hex`. Une clé qui n'est pas de 32
/// octets (le bouche-trou) refuse tout.
pub fn verify(m: &Manifest, public_key_hex: &str) -> Result<(), UpdateError> {
    if m.signature.trim().is_empty() {
        return Err(refused("manifeste non signé"));
    }
    let key = decode_hex(public_key_hex).filter(|k| k.len() == 32);
    let sig = decode_hex(&m.signature).filter(|s| s.len() == 64);
    let (Some(key), Some(sig)) = (key, sig) else {
        return Err(refused("signature illisible"));
    };
    UnparsedPublicKey::new(&ED25519, key)
        .verify(signed_payload(m).as_bytes(), &sig)
        .map_err(|_| refused("signature fausse"))
}

/// La version de `text`, si elle est plus récente que `current`, et son
/// fichier pour `kind`. Une version égale ou plus ancienne n'est pas une
/// mise à jour (pas de rejeu d'un vieux manifeste signé).
pub fn select(
    text: &str,
    public_key_hex: &str,
    current: Version,
    kind: InstallKind,
) -> Result<Option<(Version, String, Asset)>, UpdateError> {
    let manifest: Manifest =
        serde_json::from_str(text).map_err(|e| refused(&format!("manifeste illisible : {e}")))?;
    verify(&manifest, public_key_hex)?;
    let version: Version = manifest
        .version
        .parse()
        .map_err(|e: domain::update::BadVersion| refused(&e.to_string()))?;
    if version <= current {
        return Ok(None);
    }
    let wanted = asset_name(kind).ok_or_else(|| refused("aucun fichier pour ce système"))?;
    let asset = manifest
        .assets
        .iter()
        .find(|a| a.name == wanted)
        .cloned()
        .ok_or_else(|| refused(&format!("la version {version} n'a pas de {wanted}")))?;
    Ok(Some((version, manifest.notes, asset)))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};

    /// Une clé jetable (pas la clé de release) : celle de
    /// `tests/fixtures/test-signing-key.pem`.
    pub fn test_key() -> Ed25519KeyPair {
        Ed25519KeyPair::from_seed_unchecked(&[7; 32]).expect("graine")
    }

    pub fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn test_public_key_hex() -> String {
        hex(test_key().public_key().as_ref())
    }

    /// `json` avec une `signature` faite par [`test_key`].
    pub fn sign_json(json: &str) -> String {
        let m: Manifest = serde_json::from_str(json).expect("manifeste");
        let sig = hex(test_key().sign(signed_payload(&m).as_bytes()).as_ref());
        let mut v: serde_json::Value = serde_json::from_str(json).expect("json");
        v["signature"] = sig.into();
        v.to_string()
    }

    fn manifest_json(version: &str) -> String {
        format!(
            r#"{{"version":"{version}","notes":"Nouveautés\n- -d","page_url":"https://p/","assets":[
              {{"name":"shellingUnicorns-setup.msi","url":"https://p/a.msi","sha256":"aa"}},
              {{"name":"shellingUnicorns-windows-x64.exe","url":"https://p/a.exe","sha256":"bb"}},
              {{"name":"shellingUnicorns-linux-x64","url":"https://p/a","sha256":"cc"}},
              {{"name":"shellingUnicorns-macos-arm64","url":"https://p/m","sha256":"dd"}}]}}"#
        )
    }

    fn v010() -> Version {
        Version {
            major: 0,
            minor: 1,
            patch: 0,
        }
    }

    fn pick(
        json: &str,
        kind: InstallKind,
    ) -> Result<Option<(Version, String, Asset)>, UpdateError> {
        select(json, &test_public_key_hex(), v010(), kind)
    }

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

    #[test]
    fn une_version_plus_recente_signee_choisit_le_msi() {
        let (version, notes, asset) = pick(&sign_json(&manifest_json("0.2.0")), InstallKind::Msi)
            .expect("accepté")
            .expect("plus récente");
        assert_eq!(version.to_string(), "0.2.0");
        assert_eq!(notes, "Nouveautés\n- -d");
        assert_eq!(asset.url, "https://p/a.msi");
    }

    #[test]
    fn une_copie_portable_choisit_son_binaire() {
        let picked = pick(
            &sign_json(&manifest_json("0.2.0")),
            InstallKind::ReplaceBinary,
        );
        match asset_name(InstallKind::ReplaceBinary) {
            Some(name) => assert_eq!(
                picked.expect("accepté").map(|(_, _, a)| a.name).as_deref(),
                Some(name)
            ),
            None => assert!(matches!(picked, Err(UpdateError::Refused(_)))),
        }
    }

    #[test]
    fn une_version_egale_ou_plus_ancienne_n_est_pas_une_mise_a_jour() {
        for version in ["0.1.0", "0.0.9", "v0.1.0"] {
            assert_eq!(
                pick(&sign_json(&manifest_json(version)), InstallKind::Msi),
                Ok(None),
                "{version}"
            );
        }
    }

    #[test]
    fn un_manifeste_non_signe_est_refuse() {
        assert_eq!(
            pick(&manifest_json("0.2.0"), InstallKind::Msi),
            Err(refused("manifeste non signé"))
        );
    }

    #[test]
    fn un_manifeste_modifie_est_refuse() {
        let signed = sign_json(&manifest_json("0.2.0"));
        let tampered = signed.replace("https://p/a.msi", "https://evil/a.msi");
        assert_ne!(signed, tampered);
        assert_eq!(
            pick(&tampered, InstallKind::Msi),
            Err(refused("signature fausse"))
        );
    }

    #[test]
    fn une_version_changee_apres_signature_est_refusee() {
        let signed = sign_json(&manifest_json("0.2.0"));
        let tampered = signed.replace("\"0.2.0\"", "\"9.9.9\"");
        assert_ne!(signed, tampered);
        assert_eq!(
            pick(&tampered, InstallKind::Msi),
            Err(refused("signature fausse"))
        );
    }

    #[test]
    fn une_autre_cle_est_refusee() {
        let signed = sign_json(&manifest_json("0.2.0"));
        let other = hex(Ed25519KeyPair::from_seed_unchecked(&[8; 32])
            .expect("graine")
            .public_key()
            .as_ref());
        assert_eq!(
            select(&signed, &other, v010(), InstallKind::Msi),
            Err(refused("signature fausse"))
        );
    }

    #[test]
    fn une_version_sans_ce_fichier_est_refusee() {
        let json = r#"{"version":"0.2.0","page_url":"https://p/","assets":[]}"#;
        assert!(matches!(
            pick(&sign_json(json), InstallKind::Msi),
            Err(UpdateError::Refused(_))
        ));
    }

    #[test]
    fn un_manifeste_illisible_est_refuse() {
        assert!(matches!(
            pick("pas du json", InstallKind::Msi),
            Err(UpdateError::Refused(_))
        ));
    }

    #[test]
    fn la_charge_est_celle_du_script_de_signature() {
        let json = r#"{"version":"1.2.0","notes":"é","page_url":"https://p/","assets":[{"name":"a","url":"https://u/a","sha256":"00"}]}"#;
        let m: Manifest = serde_json::from_str(json).expect("manifeste");
        assert_eq!(
            signed_payload(&m),
            "update-manifest-v1\n5:1.2.0\n10:https://p/\n2:é\n1:1\n1:a\n11:https://u/a\n2:00\n"
        );
    }
}
