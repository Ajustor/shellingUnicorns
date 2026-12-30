//! Chaque dépendance au monde extérieur, sous forme de trait.
//! L'infrastructure les implémente ; les cas d'usage ne voient qu'eux.

use std::any::Any;
use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use domain::config::{ConfigIssue, RawConfig};
use domain::cursor::CursorStyle;
use domain::grid::GridSize;
use domain::profile::Profile;
use domain::session::ExitStatus;
use domain::theme::Theme;
use domain::update::Version;
use domain::view::{Scroll, SelectOp};
use domain::vt::{KeyInput, MouseInput, TermModes};

use crate::errors::{ClipboardError, ConfigError, OpenerError, SessionError, UpdateError};
use crate::grid::GridBuffer;

/// Prévient la présentation qu'une session a changé de façon visible :
/// nouvelle sortie, fin du processus, nouveau titre. Appelé depuis les fils
/// de la session après chaque changement, jamais pendant que son verrou
/// interne est tenu. Doit être rapide, ne jamais bloquer, et regrouper les
/// appels rapprochés (un drapeau atomique « déjà prévenu », remis à zéro
/// par la présentation quand elle redessine).
pub trait Notify: Send + Sync {
    fn notify(&self);
}

/// Un terminal en cours : un processus derrière un PTY (ou, au jalon 8,
/// une connexion SSH).
///
/// Vue et sélection :
/// - `write`, `paste` et `send_key` (quand la touche produit des octets)
///   ramènent la vue en bas et effacent la sélection ;
/// - `resize` efface la sélection ;
/// - une sortie du programme pendant qu'on est remonté garde la vue sur le
///   même contenu (l'offset augmente) ;
/// - `send_mouse` et `focus_changed` ne touchent ni à la vue ni à la
///   sélection ;
/// - chaque changement de vue ou de sélection appelle [`Notify`].
pub trait TerminalSession: Send {
    /// Envoie des octets au processus (saisie). Ne bloque jamais :
    /// l'implémentation les confie à un fil d'écriture (un collage long ne
    /// doit pas figer l'interface).
    fn write(&mut self, bytes: &[u8]) -> Result<(), SessionError>;
    /// Envoie une touche, encodée selon les modes courants du terminal
    /// (flèches en mode curseur application…). Ne bloque jamais.
    fn send_key(&mut self, input: &KeyInput) -> Result<(), SessionError>;
    /// Les modes courants (publiés par le fil d'analyse ; ne prend pas le
    /// verrou interne).
    fn modes(&self) -> TermModes;
    /// Déplace la vue dans l'historique.
    fn scroll(&mut self, scroll: Scroll);
    /// Commence, étend ou efface la sélection (coordonnées de la vue).
    fn select(&mut self, op: SelectOp);
    /// Le texte sélectionné (lignes jointes par `\n`, blancs de fin de
    /// ligne retirés), ou `None` si rien n'est sélectionné (une sélection
    /// vide n'en est pas une).
    fn selection_text(&self) -> Option<String>;
    /// Une sélection non vide existe (sans en construire le texte).
    fn has_selection(&self) -> bool;
    /// Un événement souris pour l'application, encodé selon les modes ;
    /// rien si les modes ne le demandent pas. Ne bloque jamais.
    fn send_mouse(&mut self, input: &MouseInput) -> Result<(), SessionError>;
    /// Colle du texte, filtré et encadré selon les modes
    /// ([`domain::vt::encode_paste`]). Ne bloque jamais.
    fn paste(&mut self, text: &str) -> Result<(), SessionError>;
    /// La fenêtre prend ou perd le focus (rapporté si le mode le demande).
    fn focus_changed(&mut self, focused: bool) -> Result<(), SessionError>;
    /// Change la taille de la grille et prévient le processus.
    fn resize(&mut self, size: GridSize) -> Result<(), SessionError>;
    /// Copie les lignes de la vue, le curseur (caché hors de la vue), l'état
    /// du défilement et la sélection (`CellFlags::SELECTED`) dans `grid`
    /// (redimensionnée si besoin). Ne garde le verrou interne que le temps de la copie.
    fn snapshot_into(&self, grid: &mut GridBuffer);
    /// Le code de sortie, une fois le processus terminé. Lu après un
    /// [`Notify`].
    fn exit_status(&self) -> Option<ExitStatus>;
    /// Le titre demandé par le programme (OSC 0/2), s'il y en a un. Lu
    /// après un [`Notify`].
    fn title(&self) -> Option<String>;
    /// Le dernier dossier courant annoncé par le shell (OSC 7, adresse
    /// `file://` de cette machine), `None` s'il n'en a jamais annoncé.
    /// Son existence n'est pas vérifiée.
    fn current_dir(&self) -> Option<PathBuf>;
    /// Le compteur des octets reçus du programme et analysés depuis
    /// l'ouverture (mesures du flot et du démarrage), lisible depuis
    /// n'importe quel fil sans la session.
    fn bytes_counter(&self) -> Arc<AtomicU64>;
    /// La valeur du compteur (sans verrou).
    fn bytes_received(&self) -> u64 {
        self.bytes_counter().load(Ordering::Relaxed)
    }
    /// Les couleurs du thème, pour répondre aux demandes du programme
    /// (OSC 4, 10, 11, 12). Ne change pas l'affichage.
    fn set_colors(&mut self, theme: &Theme);
    /// La taille d'une cellule en pixels physiques, pour répondre à
    /// `CSI 14 t` (taille de la zone de texte en pixels).
    fn set_cell_pixels(&mut self, width: u16, height: u16);
    /// Le curseur réglé (`[cursor]`) : celui que le terminal montre tant
    /// que le programme n'en demande pas un autre (DECSCUSR), et après
    /// DECSCUSR 0. Vaut tout de suite ; l'historique ne change pas.
    fn set_default_cursor(&mut self, style: CursorStyle, blink: bool);
    /// Arrête le processus (fermeture du panneau). Ne bloque pas : la fin
    /// est signalée comme d'habitude par [`Notify`] et `exit_status`. Un
    /// processus encore en vie est alors rapporté « tué » (`code: None`),
    /// sur tous les systèmes ; sans effet si le processus a déjà fini.
    fn close(&mut self);
}

/// Ouvre des sessions.
pub trait SessionFactory: Send {
    fn open(
        &mut self,
        profile: &Profile,
        size: GridSize,
        notify: Arc<dyn Notify>,
    ) -> Result<Box<dyn TerminalSession>, SessionError>;
    /// Les lignes d'historique des sessions ouvertes ensuite.
    fn set_scrollback(&mut self, lines: u32);
    /// Le thème et la taille d'une cellule en pixels dont partent les
    /// réponses (OSC 4/10/11/12, CSI 14 t) des sessions ouvertes ensuite :
    /// juste dès la première question, avant tout `set_colors`.
    fn set_replies(&mut self, theme: &Theme, cell_pixels: (u16, u16));
    /// Le curseur réglé des sessions ouvertes ensuite (voir
    /// [`TerminalSession::set_default_cursor`]).
    fn set_default_cursor(&mut self, style: CursorStyle, blink: bool);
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
    /// La ligne de chaque clé lue (`font.size` → 4, `keys` → la ligne de
    /// la table) : [`LoadConfig`](crate::use_cases::load_config::LoadConfig)
    /// en préfixe les problèmes trouvés à la validation.
    pub lines: HashMap<String, usize>,
}

/// Les thèmes du dossier `themes/`, et les problèmes de leurs fichiers
/// (clé : le fichier, `themes/nuit.toml`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReadThemes {
    pub themes: Vec<Theme>,
    pub issues: Vec<ConfigIssue>,
}

/// Une surveillance en cours : elle s'arrête quand on lâche la garde
/// (jamais lue, seulement gardée).
pub struct Watch(#[allow(dead_code)] Box<dyn Any + Send>);

impl Watch {
    /// `guard` arrête la surveillance quand il est lâché.
    pub fn new(guard: impl Any + Send) -> Self {
        Self(Box::new(guard))
    }
}

impl fmt::Debug for Watch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Watch")
    }
}

/// Lit config.toml et les thèmes, les surveille.
pub trait ConfigStore: Send + Sync {
    /// Le fichier lu, ou `None` s'il n'y a pas encore de fichier. Une erreur
    /// seulement quand le fichier entier est illisible (I/O, TOML invalide).
    fn load(&self) -> Result<Option<ReadConfig>, ConfigError>;
    /// Les thèmes du dossier `themes/` (absent : aucun).
    fn themes(&self) -> ReadThemes;
    /// Le chemin de config.toml (pour l'ouvrir) ; `None` si le système n'a
    /// pas de dossier de configuration.
    fn path(&self) -> Option<PathBuf>;
    /// Écrit le modèle commenté si le fichier n'existe pas (jamais par-dessus
    /// un fichier existant). Rend son chemin.
    fn ensure_template(&self) -> Result<PathBuf, ConfigError>;
    /// Appelle `changed` (sur un autre fil, une fois par lot de
    /// changements) quand config.toml ou un thème change ; s'arrête quand
    /// le [`Watch`] rendu est lâché.
    fn watch(&self, changed: Box<dyn Fn() + Send + Sync>) -> Result<Watch, ConfigError>;
}

/// Ouvre un fichier dans l'application que le système lui associe.
pub trait Opener: Send + Sync {
    /// Ne bloque pas : l'éditeur vit sa vie.
    fn open(&self, path: &Path) -> Result<(), OpenerError>;
    /// Ouvre une page dans le navigateur du système (le site des versions).
    fn open_url(&self, url: &str) -> Result<(), OpenerError>;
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

/// Une version téléchargée et vérifiée, à passer à [`Updates::install`] :
/// il ne s'obtient normalement que par `download` (seul l'adaptateur le construit).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Downloaded {
    release: Release,
}

impl Downloaded {
    /// Créé par l'adaptateur une fois le SHA-256 vérifié.
    pub fn new(release: Release) -> Self {
        Self { release }
    }

    pub fn release(&self) -> &Release {
        &self.release
    }
}

/// Le site des versions : ce qui est sorti, son téléchargement (vérifié)
/// et son installation.
pub trait Updates: Send {
    /// La version plus récente pour cette plateforme, s'il y en a une.
    fn latest(&mut self) -> Result<Option<Release>, UpdateError>;
    /// Télécharge `release` et vérifie son SHA-256.
    fn download(&mut self, release: &Release) -> Result<Downloaded, UpdateError>;
    /// Installe ce qui a été téléchargé.
    fn install(&mut self, downloaded: Downloaded) -> Result<Applied, UpdateError>;
}

/// Une police du système, telle que [`SystemFonts`] la désigne : un
/// identifiant propre à l'adaptateur, l'index de la face dans son fichier
/// (collections `.ttc`), sa famille.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FontFace {
    pub id: u64,
    pub index: u32,
    pub family: String,
    /// La police se dit à chasse fixe.
    pub monospaced: bool,
}

/// Une famille cherchée, dans un style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaceQuery<'a> {
    pub family: &'a str,
    pub bold: bool,
    pub italic: bool,
}

/// Les polices installées sur le système (découverte, en lecture seule).
///
/// Les octets d'une police ne sont que prêtés, le temps d'un appel à
/// [`SystemFonts::with_data`] : l'adaptateur projette le fichier en mémoire
/// sans le copier (une police CJK pèse 20 Mo) et sans `unsafe` dans nos
/// crates, ce qui interdit de garder la projection au-delà de l'appel.
pub trait SystemFonts: Send + Sync {
    /// Une police de cette famille (nom sans égard à la casse), dans ce
    /// style s'il existe vraiment : `None` si la famille est absente, ou si
    /// le gras ou l'italique demandés n'y sont pas.
    fn family(&self, query: &FaceQuery<'_>) -> Option<FontFace>;
    /// Une police du système qui contient `ch` (ordre : liste préférée de
    /// la plateforme, polices « Nerd Font » d'abord pour la zone privée
    /// U+E000–U+F8FF et U+F0000+, puis toutes les autres). Le résultat est
    /// mémorisé, ratés compris.
    fn covering(&self, ch: char) -> Option<FontFace>;
    /// Prête à `read` les octets du fichier de `face` et l'index de la face.
    /// `false` si le fichier n'a pas pu être lu (`read` n'est pas appelé).
    fn with_data(&self, face: &FontFace, read: &mut dyn FnMut(&[u8], u32)) -> bool;
}
