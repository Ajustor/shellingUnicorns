//! Les règles des mises à jour : versions, politique, fréquence, redémarrage.

use std::fmt;
use std::str::FromStr;

use thiserror::Error;

/// Ce que l'app fait d'une nouvelle version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpdatePolicy {
    /// Télécharger et installer ; effet au prochain lancement.
    #[default]
    Automatic,
    /// Prévenir seulement.
    NotifyOnly,
    /// Ne jamais vérifier (poste géré par un service informatique).
    Off,
}

/// Une valeur de `updates` qui n'existe pas.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("« {0} » n'est pas permis (automatic, notify, off)")]
pub struct BadUpdatePolicy(pub String);

impl FromStr for UpdatePolicy {
    type Err = BadUpdatePolicy;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.trim().to_ascii_lowercase().as_str() {
            "automatic" => Ok(Self::Automatic),
            "notify" => Ok(Self::NotifyOnly),
            "off" => Ok(Self::Off),
            _ => Err(BadUpdatePolicy(text.trim().to_string())),
        }
    }
}

/// Un numéro de version `majeur.mineur.correctif`, avec un `v` facultatif.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

/// Un texte qui n'est pas un numéro de version.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("« {0} » n'est pas un numéro de version")]
pub struct BadVersion(pub String);

impl FromStr for Version {
    type Err = BadVersion;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bad = || BadVersion(text.to_string());
        let trimmed = text.trim();
        let digits = trimmed.strip_prefix('v').unwrap_or(trimmed);
        let mut parts = digits.split('.').map(|part| {
            if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) {
                part.parse::<u64>().map_err(|_| bad())
            } else {
                Err(bad())
            }
        });
        let mut next = || parts.next().ok_or_else(bad)?;
        let version = Self {
            major: next()?,
            minor: next()?,
            patch: next()?,
        };
        match parts.next() {
            None => Ok(version),
            Some(_) => Err(bad()),
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Une vérification par jour.
pub const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;

/// Faut-il vérifier maintenant (`now`, en secondes depuis l'époque Unix),
/// sachant la dernière vérification ? Une horloge qui recule compte comme
/// une vérification due.
pub fn should_check(last: Option<u64>, now: u64) -> bool {
    match last {
        None => true,
        Some(last) => last > now || now - last > CHECK_INTERVAL_SECS,
    }
}

/// Redémarrer pour appliquer une mise à jour tuerait les `live` processus
/// en cours : il faut alors le confirmer. Le terminal ne redémarre jamais seul.
pub fn restart_needs_confirmation(live: usize) -> bool {
    live > 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn v(major: u64, minor: u64, patch: u64) -> Version {
        Version {
            major,
            minor,
            patch,
        }
    }

    #[rstest]
    #[case("0.1.0", v(0, 1, 0))]
    #[case("v1.12.3", v(1, 12, 3))]
    #[case(" 2.0.10\n", v(2, 0, 10))]
    fn une_version_se_lit(#[case] text: &str, #[case] expected: Version) {
        assert_eq!(text.parse::<Version>(), Ok(expected));
    }

    #[rstest]
    #[case("")]
    #[case("1.2")]
    #[case("1.2.3.4")]
    #[case("1.x.3")]
    #[case("1.2.3-beta")]
    #[case("-1.2.3")]
    #[case("1..3")]
    fn une_mauvaise_version_est_refusee(#[case] text: &str) {
        assert_eq!(text.parse::<Version>(), Err(BadVersion(text.to_string())));
    }

    #[test]
    fn les_versions_se_comparent_par_nombre() {
        assert!(v(0, 10, 0) > v(0, 9, 9));
        assert!(v(1, 0, 0) > v(0, 99, 99));
        assert!(v(0, 1, 1) > v(0, 1, 0));
    }

    #[test]
    fn une_version_s_ecrit() {
        assert_eq!(v(0, 1, 2).to_string(), "0.1.2");
        assert_eq!(
            BadVersion("x".into()).to_string(),
            "« x » n'est pas un numéro de version"
        );
    }

    #[rstest]
    #[case(None, 1_000, true)]
    #[case(Some(1_000), 1_000 + 60, false)]
    #[case(Some(1_000), 1_000 + CHECK_INTERVAL_SECS, false)]
    #[case(Some(1_000), 1_000 + CHECK_INTERVAL_SECS + 1, true)]
    #[case(Some(5_000), 1_000, true)]
    fn on_verifie_une_fois_par_jour(
        #[case] last: Option<u64>,
        #[case] now: u64,
        #[case] expected: bool,
    ) {
        assert_eq!(should_check(last, now), expected);
    }

    #[rstest]
    #[case(0, false)]
    #[case(1, true)]
    #[case(3, true)]
    fn redemarrer_avec_des_processus_demande_confirmation(
        #[case] live: usize,
        #[case] expected: bool,
    ) {
        assert_eq!(restart_needs_confirmation(live), expected);
    }

    #[test]
    fn les_mises_a_jour_sont_automatiques_par_defaut() {
        assert_eq!(UpdatePolicy::default(), UpdatePolicy::Automatic);
    }

    #[rstest]
    #[case("automatic", UpdatePolicy::Automatic)]
    #[case(" Notify ", UpdatePolicy::NotifyOnly)]
    #[case("OFF", UpdatePolicy::Off)]
    fn la_politique_se_lit(#[case] text: &str, #[case] expected: UpdatePolicy) {
        assert_eq!(text.parse::<UpdatePolicy>(), Ok(expected));
    }

    #[test]
    fn une_politique_inconnue_est_refusee_avec_les_valeurs_permises() {
        assert_eq!(
            "jamais".parse::<UpdatePolicy>().map_err(|e| e.to_string()),
            Err("« jamais » n'est pas permis (automatic, notify, off)".to_string())
        );
    }
}
