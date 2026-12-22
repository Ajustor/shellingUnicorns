//! Les erreurs des ports : ce que le monde extérieur peut refuser.

use thiserror::Error;

/// Une session de terminal (locale ou, plus tard, SSH) qui échoue.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SessionError {
    #[error("impossible de lancer « {program} » : {reason}")]
    Spawn { program: String, reason: String },
    #[error("la session ne répond plus : {0}")]
    Io(String),
    #[error("la session est terminée")]
    Exited,
}

/// config.toml illisible : l'app démarre alors avec les défauts. Les
/// messages ne nomment pas le fichier : `LoadConfig` les range sous la clé
/// « config.toml ».
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConfigError {
    #[error("illisible : {0}")]
    Io(String),
    #[error("ligne {line} : {message}")]
    Parse { line: usize, message: String },
}

/// Le système n'a pas pu ouvrir un fichier dans son éditeur.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("impossible d'ouvrir le fichier : {0}")]
pub struct OpenerError(pub String);

/// Le presse-papiers du système a refusé.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("presse-papiers indisponible : {0}")]
pub struct ClipboardError(pub String);

/// Une mise à jour qui n'a pas pu se faire. Rien n'est remplacé.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum UpdateError {
    #[error("le site des mises à jour est injoignable : {0}")]
    Network(String),
    /// Signature ou somme de contrôle fausse : rien n'en est utilisé.
    #[error("mise à jour refusée : {0}")]
    Refused(String),
    #[error("la mise à jour n'a pas pu s'installer : {0}")]
    Install(String),
}
