//! Le dossier courant annoncé par le shell (OSC 7), repéré dans les octets
//! lus du PTY : alacritty_terminal 0.26 (vte 0.15) ignore cette séquence.
//!
//! Le repérage se fait dans le fil de lecture, sur le paquet lu, avant son
//! envoi au fil d'analyse : ni copie, ni verrou du `Term`. Hors séquence,
//! seul un `memchr` cherche le prochain `ESC`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use domain::working_dir::{decode_osc7, PathStyle};

/// Ce qui suit `ESC` dans une annonce : `] 7 ;`.
const PREFIX: &[u8] = b"]7;";
/// Longueur maximale de l'adresse : au-delà, la séquence est abandonnée.
pub const MAX_PAYLOAD: usize = 4096;

const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Hors séquence : on cherche `ESC`.
    Ground,
    /// `ESC` vu, suivi de `n` octets de [`PREFIX`].
    Prefix(usize),
    /// Dans l'adresse, jusqu'à `BEL` ou `ESC \`.
    Payload,
    /// `ESC` vu dans l'adresse : `\` la termine.
    PayloadEsc,
}

/// Repère les `ESC ] 7 ; adresse (BEL | ESC \)`, même coupées entre deux
/// paquets.
#[derive(Debug)]
pub struct Osc7Scanner {
    state: State,
    payload: Vec<u8>,
}

impl Default for Osc7Scanner {
    fn default() -> Self {
        Self::new()
    }
}

impl Osc7Scanner {
    pub fn new() -> Self {
        Self {
            state: State::Ground,
            payload: Vec::new(),
        }
    }

    /// Examine `bytes`, la suite de ceux déjà vus ; `found` reçoit
    /// l'adresse de chaque annonce terminée.
    pub fn feed(&mut self, bytes: &[u8], mut found: impl FnMut(&[u8])) {
        let mut i = 0;
        while i < bytes.len() {
            match self.state {
                State::Ground => match memchr::memchr(ESC, &bytes[i..]) {
                    None => return,
                    Some(at) => {
                        i += at + 1;
                        self.state = State::Prefix(0);
                    }
                },
                State::Prefix(matched) => {
                    if bytes[i] == PREFIX[matched] {
                        i += 1;
                        if matched + 1 == PREFIX.len() {
                            self.payload.clear();
                            self.state = State::Payload;
                        } else {
                            self.state = State::Prefix(matched + 1);
                        }
                    } else {
                        // Pas une annonce : cet octet est réexaminé hors
                        // séquence (il peut être un nouvel `ESC`).
                        self.state = State::Ground;
                    }
                }
                State::Payload => {
                    let rest = &bytes[i..];
                    let end = memchr::memchr2(BEL, ESC, rest);
                    let part = &rest[..end.unwrap_or(rest.len())];
                    if self.payload.len() + part.len() > MAX_PAYLOAD {
                        // Trop longue : abandonnée, le terminateur éventuel
                        // réexaminé hors séquence.
                        self.abandon();
                        i += part.len();
                        continue;
                    }
                    self.payload.extend_from_slice(part);
                    match end {
                        None => return,
                        Some(at) => {
                            i += at + 1;
                            if rest[at] == BEL {
                                self.finish(&mut found);
                            } else {
                                self.state = State::PayloadEsc;
                            }
                        }
                    }
                }
                State::PayloadEsc => {
                    if bytes[i] == b'\\' {
                        i += 1;
                        self.finish(&mut found);
                    } else {
                        // `ESC` suivi d'autre chose : l'annonce est
                        // interrompue, cet `ESC` en commence peut-être une
                        // autre.
                        self.abandon();
                        self.state = State::Prefix(0);
                    }
                }
            }
        }
    }

    fn finish(&mut self, found: &mut impl FnMut(&[u8])) {
        found(&self.payload);
        self.abandon();
    }

    fn abandon(&mut self) {
        self.payload.clear();
        // La mémoire d'une longue adresse n'est pas gardée.
        self.payload.shrink_to(256);
        self.state = State::Ground;
    }
}

/// Le nom de cette machine, lu une fois (vide s'il est illisible : seuls
/// un hôte vide et `localhost` valent alors).
pub fn local_host() -> &'static str {
    static HOST: OnceLock<String> = OnceLock::new();
    HOST.get_or_init(read_host_name)
}

#[cfg(windows)]
fn read_host_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

#[cfg(unix)]
fn read_host_name() -> String {
    nix::unistd::gethostname()
        .ok()
        .and_then(|name| name.into_string().ok())
        .unwrap_or_default()
}

#[cfg(not(any(windows, unix)))]
fn read_host_name() -> String {
    String::new()
}

/// Le dernier dossier annoncé, partagé entre le fil de lecture (qui
/// l'écrit, rarement) et la session.
pub type SharedDir = Arc<Mutex<Option<PathBuf>>>;

/// Le repérage et le décodage des annonces d'une session.
#[derive(Debug)]
pub struct DirTracker {
    scanner: Osc7Scanner,
    host: &'static str,
    style: PathStyle,
    current: SharedDir,
}

impl DirTracker {
    pub fn new(current: SharedDir) -> Self {
        Self::with(current, local_host(), PathStyle::native())
    }

    pub fn with(current: SharedDir, host: &'static str, style: PathStyle) -> Self {
        Self {
            scanner: Osc7Scanner::new(),
            host,
            style,
            current,
        }
    }

    /// Examine un paquet lu du PTY. Une annonce refusée (autre hôte,
    /// adresse illisible) laisse le dossier précédent.
    pub fn feed(&mut self, bytes: &[u8]) {
        let (host, style, current) = (self.host, self.style, &self.current);
        self.scanner.feed(bytes, |uri| {
            if let Some(dir) = decode_osc7(uri, host, style) {
                *current.lock().unwrap_or_else(PoisonError::into_inner) = Some(dir);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn scan(chunks: &[&[u8]]) -> Vec<Vec<u8>> {
        let mut scanner = Osc7Scanner::new();
        let mut found = Vec::new();
        for chunk in chunks {
            scanner.feed(chunk, |uri| found.push(uri.to_vec()));
        }
        found
    }

    #[rstest]
    #[case::bel(b"avant\x1b]7;file:///tmp\x07apres", &[b"file:///tmp" as &[u8]])]
    #[case::st(b"\x1b]7;file:///tmp\x1b\\", &[b"file:///tmp" as &[u8]])]
    #[case::deux(b"\x1b]7;a\x07x\x1b]7;b\x1b\\", &[b"a" as &[u8], b"b"])]
    #[case::vide(b"\x1b]7;\x07", &[b"" as &[u8]])]
    #[case::entre_couleurs(b"\x1b[31mx\x1b[0m\x1b]7;u\x07\x1b[1m", &[b"u" as &[u8]])]
    #[case::double_esc(b"\x1b\x1b]7;u\x07", &[b"u" as &[u8]])]
    #[case::interrompue_par_esc(b"\x1b]7;abc\x1b]7;u\x07", &[b"u" as &[u8]])]
    fn annonces_reperees(#[case] bytes: &[u8], #[case] expected: &[&[u8]]) {
        assert_eq!(scan(&[bytes]), expected);
    }

    #[rstest]
    #[case::titre(b"\x1b]0;titre\x07")]
    #[case::osc_777(b"\x1b]777;notify\x07")]
    #[case::osc_70(b"\x1b]70;x\x07")]
    #[case::sans_point_virgule(b"\x1b]7\x07")]
    #[case::csi(b"\x1b[7;1H")]
    #[case::non_terminee(b"\x1b]7;file:///tmp")]
    #[case::texte(b"du texte sans echappement")]
    fn rien_d_autre(#[case] bytes: &[u8]) {
        assert!(scan(&[bytes]).is_empty());
    }

    #[test]
    fn une_annonce_coupee_a_chaque_position_est_reperee() {
        let bytes: &[u8] = b"ab\x1b[1m\x1b]7;file://h/C:/x\x1b\\cd\x1b]7;file:///y\x07";
        for cut in 0..=bytes.len() {
            let (a, b) = bytes.split_at(cut);
            assert_eq!(
                scan(&[a, b]),
                vec![b"file://h/C:/x".to_vec(), b"file:///y".to_vec()],
                "coupure à {cut}"
            );
        }
        // Un octet à la fois.
        let singles: Vec<&[u8]> = bytes.chunks(1).collect();
        assert_eq!(scan(&singles).len(), 2);
    }

    #[test]
    fn une_adresse_trop_longue_est_abandonnee_et_la_suivante_reperee() {
        let mut long = b"\x1b]7;".to_vec();
        long.extend(std::iter::repeat_n(b'a', MAX_PAYLOAD + 1));
        long.extend_from_slice(b"\x07\x1b]7;ok\x07");
        assert_eq!(scan(&[&long]), vec![b"ok".to_vec()]);
        // Coupée en paquets : de même.
        let chunks: Vec<&[u8]> = long.chunks(1000).collect();
        assert_eq!(scan(&chunks), vec![b"ok".to_vec()]);
    }

    #[test]
    fn une_adresse_de_la_longueur_maximale_passe() {
        let mut bytes = b"\x1b]7;".to_vec();
        bytes.extend(std::iter::repeat_n(b'a', MAX_PAYLOAD));
        bytes.push(0x07);
        assert_eq!(scan(&[&bytes])[0].len(), MAX_PAYLOAD);
    }

    #[test]
    fn le_suivi_garde_la_derniere_annonce_valide() {
        let current: SharedDir = Arc::default();
        let mut tracker = DirTracker::with(Arc::clone(&current), "licorne", PathStyle::Unix);
        tracker.feed(b"\x1b]7;file://licorne/home/x\x07");
        assert_eq!(*current.lock().unwrap(), Some(PathBuf::from("/home/x")));
        // Une session SSH distante : ignorée.
        tracker.feed(b"\x1b]7;file://serveur/srv\x07");
        assert_eq!(*current.lock().unwrap(), Some(PathBuf::from("/home/x")));
        tracker.feed(b"\x1b]7;file:///home/x/d%C3%A9p%C3%B4t\x1b\\");
        assert_eq!(
            *current.lock().unwrap(),
            Some(PathBuf::from("/home/x/dépôt"))
        );
    }
}
