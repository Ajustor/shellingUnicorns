//! Chaque dépendance au monde extérieur, sous forme de trait.
//! L'infrastructure les implémente ; les cas d'usage ne voient qu'eux.

use std::sync::Arc;

use domain::config::{ConfigIssue, RawConfig};
use domain::grid::GridSize;
use domain::profile::Profile;
use domain::session::ExitStatus;
use domain::update::Version;

use crate::errors::{ClipboardError, ConfigError, SessionError, UpdateError};
use crate::grid::GridBuffer;

/// Prévient la présentation qu'une session a produit quelque chose à
/// dessiner. Appelé depuis le fil de lecture de la session : doit être
/// rapide et ne jamais bloquer.
pub trait Notify: Send + Sync {
    fn notify(&self);
}

/// Un terminal en cours : un processus derrière un PTY (ou, au jalon 8,
/// une connexion SSH).
pub trait TerminalSession: Send {
    /// Envoie des octets au processus (saisie, collage).
    fn write(&mut self, bytes: &[u8]) -> Result<(), SessionError>;
    /// Change la taille de la grille et prévient le processus.
    fn resize(&mut self, size: GridSize) -> Result<(), SessionError>;
    /// Copie les lignes visibles et le curseur dans `grid` (redimensionnée
    /// si besoin). Ne garde le verrou interne que le temps de la copie.
    fn snapshot_into(&self, grid: &mut GridBuffer);
    /// Le code de sortie, une fois le processus terminé.
    fn exit_status(&self) -> Option<ExitStatus>;
    /// Le titre demandé par le programme (OSC 0/2), s'il y en a un.
    fn title(&self) -> Option<String>;
}

/// Ouvre des sessions.
pub trait SessionFactory: Send {
    fn open(
        &mut self,
        profile: &Profile,
        size: GridSize,
        notify: Arc<dyn Notify>,
    ) -> Result<Box<dyn TerminalSession>, SessionError>;
}

/// Les shells présents sur ce système, le plus adapté en premier
/// (pwsh, puis powershell, puis cmd sous Windows ; `$SHELL` ailleurs).
pub trait ShellDetector: Send + Sync {
    fn profiles(&self) -> Vec<Profile>;
}

/// config.toml lu : les valeurs brutes, et ce que la lecture a écarté
/// (une valeur du mauvais type comme `font.size = "grand"`, une clé
/// inconnue), chaque problème nommant sa clé.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReadConfig {
    pub raw: RawConfig,
    pub issues: Vec<ConfigIssue>,
}

/// Lit config.toml.
pub trait ConfigStore: Send + Sync {
    /// Le fichier lu, ou `None` s'il n'y a pas encore de fichier. Une erreur
    /// seulement quand le fichier entier est illisible (I/O, TOML invalide).
    fn load(&self) -> Result<Option<ReadConfig>, ConfigError>;
}

/// Le presse-papiers du système.
pub trait Clipboard: Send {
    fn text(&mut self) -> Result<Option<String>, ClipboardError>;
    fn set_text(&mut self, text: &str) -> Result<(), ClipboardError>;
}

/// Une version plus récente que l'app, lue dans un manifeste dont la
/// signature est vérifiée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// Sa section du CHANGELOG.
    pub notes: String,
}

/// Quand une mise à jour installée prend effet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// L'exécutable a été remplacé : au prochain lancement.
    NextLaunch,
    /// L'installeur se lance quand l'app se ferme (Windows, .msi).
    OnQuit,
}

/// Le site des versions : ce qui est sorti, son téléchargement (vérifié)
/// et son installation.
pub trait Updates: Send {
    /// La version plus récente pour cette plateforme, s'il y en a une.
    fn latest(&mut self) -> Result<Option<Release>, UpdateError>;
    /// Télécharge `release` et vérifie son SHA-256 ; gardé pour `install`.
    fn download(&mut self, release: &Release) -> Result<(), UpdateError>;
    /// Installe ce qui a été téléchargé.
    fn install(&mut self) -> Result<Applied, UpdateError>;
}
