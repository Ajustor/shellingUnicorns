//! Bancs d'essai de la grille : l'analyse des octets du programme (texte
//! seul, couleurs 24 bits), le repérage d'OSC 7 que fait le fil de lecture
//! sur les mêmes octets, et la copie de l'écran que fait chaque image.
//!
//! `RUSTC_WRAPPER= cargo bench -p infrastructure --bench grille`

use std::hint::black_box;

use application::grid::GridBuffer;
use criterion::{criterion_group, criterion_main, BatchSize, Criterion, Throughput};
use domain::grid::GridSize;
use infrastructure::headless::HeadlessTerm;
use infrastructure::osc7::Osc7Scanner;

/// Les octets analysés par itération.
const VOLUME: usize = 4 * 1024 * 1024;
const SIZE: GridSize = GridSize {
    cols: 120,
    rows: 40,
};
const SCROLLBACK: usize = 10_000;

const WORDS: [&str; 12] = [
    "licorne", "terminal", "grille", "atlas", "glyphe", "shell", "flot", "octet", "image",
    "curseur", "couleur", "police",
];

/// Des lignes de mots de 80 à 120 colonnes (suite fixe), jusqu'à
/// `VOLUME` octets ; `colors` : chaque mot dans une couleur 24 bits.
fn text(colors: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(VOLUME + 1024);
    let mut seed: u32 = 42;
    let mut next = || {
        // Congruence linéaire : la même suite à chaque lancement.
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        seed >> 16
    };
    while out.len() < VOLUME {
        let width = 80 + (next() % 41) as usize;
        let mut columns = 0;
        while columns < width {
            let word = WORDS[next() as usize % WORDS.len()];
            if colors {
                let (r, g, b) = (next() % 256, next() % 256, next() % 256);
                out.extend_from_slice(format!("\x1b[38;2;{r};{g};{b}m{word}\x1b[0m ").as_bytes());
            } else {
                out.extend_from_slice(word.as_bytes());
                out.push(b' ');
            }
            columns += word.len() + 1;
        }
        out.extend_from_slice(b"\r\n");
    }
    out
}

fn analyse(c: &mut Criterion) {
    let mut group = c.benchmark_group("analyse");
    // 4 Mo par itération : 100 échantillons dépasseraient les 5 s.
    group.sample_size(30);
    for (name, colors) in [("texte", false), ("couleurs", true)] {
        let bytes = text(colors);
        group.throughput(Throughput::Bytes(bytes.len() as u64));
        group.bench_function(name, |b| {
            // Un terminal neuf par itération (historique vide au départ),
            // sa création hors de la mesure.
            b.iter_batched_ref(
                || HeadlessTerm::new(SIZE, SCROLLBACK),
                |term| term.feed(black_box(&bytes)),
                BatchSize::LargeInput,
            );
        });
    }
    group.finish();
}

/// Le repérage d'OSC 7, par paquets de la taille d'une lecture du PTY
/// (16 Kio) : à comparer au débit de `analyse`.
fn osc7(c: &mut Criterion) {
    let mut group = c.benchmark_group("osc7");
    for (name, colors) in [("texte", false), ("couleurs", true)] {
        let bytes = text(colors);
        group.throughput(Throughput::Bytes(bytes.len() as u64));
        group.bench_function(name, |b| {
            b.iter(|| {
                let mut scanner = Osc7Scanner::new();
                let mut found = 0_usize;
                for chunk in black_box(&bytes).chunks(16 * 1024) {
                    scanner.feed(chunk, |_| found += 1);
                }
                found
            });
        });
    }
    group.finish();
}

fn instantane(c: &mut Criterion) {
    // Un écran plein, en couleurs, et un historique rempli.
    let mut term = HeadlessTerm::new(SIZE, SCROLLBACK);
    term.feed(&text(true)[..512 * 1024]);
    let mut grid = GridBuffer::new(SIZE);
    c.bench_function("instantane/120x40", |b| {
        b.iter(|| term.snapshot_into(black_box(&mut grid)));
    });
}

criterion_group!(benches, analyse, osc7, instantane);
criterion_main!(benches);
