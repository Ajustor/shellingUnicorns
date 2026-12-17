# Jalon 1 — Squelette de shellingUnicorns : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Un workspace Cargo à cinq crates, vérifié en CI sur Windows, macOS et Linux, qui ouvre une fenêtre sans cadre avec la barre de titre `unicorns-ui`, dessinée par notre propre boucle winit + wgpu + egui (sans eframe).

**Architecture:** Clean architecture comme dictatingUnicorns (`domain`, `application`, `infrastructure`, `presentation`, `app`). Le domaine porte une première règle pure, `GridSize::fit` (combien de colonnes et de lignes tiennent dans une surface), testée en TDD et affichée dans la fenêtre. La présentation possède la boucle winit, la surface wgpu et le rendu egui ; `app` ne fait que lancer `presentation::run()`.

**Tech Stack:** Rust 1.95+, winit 0.30, wgpu 30, egui / egui-winit / egui-wgpu 0.38, unicorns-ui 0.6.1, pollster 1, thiserror 2, rstest 0.29.

**Référence :** `docs/BRIEF.md` (sections « Choix techniques », « Architecture clean », « Plan de mise en œuvre », jalon 1). Toutes les commandes shell sont préfixées par `rtk`.

**Versions liées :** winit 0.30 et wgpu 30 sont celles qu'utilisent egui-winit 0.38.1 (`winit ^0.30.13`) et egui-wgpu 0.38.1 (`wgpu ^30.0`). Ne pas prendre winit 0.31 (bêta) ni wgpu 31 : egui-wgpu ne compilerait plus.

---

## Structure des fichiers

| Fichier | Rôle |
| --- | --- |
| `Cargo.toml` | Workspace, versions partagées, lints, profil release |
| `.gitignore`, `.gitattributes`, `clippy.toml`, `LICENSE` | Fichiers de dépôt, repris de dictatingUnicorns |
| `crates/domain/src/lib.rs` | Racine du domaine |
| `crates/domain/src/grid.rs` | `CellSize`, `GridSize::fit` et leurs tests |
| `crates/application/src/lib.rs` | Racine vide (ports au jalon 2) |
| `crates/infrastructure/src/lib.rs` | Racine vide (adaptateurs au jalon 3) |
| `crates/presentation/src/lib.rs` | `run()` et `PresentationError` |
| `crates/presentation/src/gpu.rs` | Instance, adaptateur, device, surface wgpu ; acquisition d'image |
| `crates/presentation/src/chrome.rs` | L'interface egui : barre de titre, zone centrale, bords de redimensionnement |
| `crates/presentation/src/window.rs` | Boucle winit (`ApplicationHandler`), état egui-winit, rendu egui-wgpu |
| `crates/app/src/main.rs` | Point d'entrée : logs, `presentation::run()` |
| `scripts/check-architecture.sh` | Règle de dépendance des couches |
| `.github/workflows/ci.yml` | fmt, clippy, tests sur trois OS, architecture, couverture du domaine |

---

### Task 1 : Workspace et crates vides

**Files:**
- Create: `Cargo.toml`, `.gitignore`, `.gitattributes`, `clippy.toml`, `LICENSE`
- Create: `crates/domain/Cargo.toml`, `crates/domain/src/lib.rs`
- Create: `crates/application/Cargo.toml`, `crates/application/src/lib.rs`
- Create: `crates/infrastructure/Cargo.toml`, `crates/infrastructure/src/lib.rs`
- Create: `crates/presentation/Cargo.toml`, `crates/presentation/src/lib.rs`
- Create: `crates/app/Cargo.toml`, `crates/app/src/main.rs`

- [ ] **Step 1 : Créer `Cargo.toml` à la racine**

```toml
[workspace]
members = ["crates/*"]
resolver = "2"

[workspace.package]
version = "0.0.1"
edition = "2021"
rust-version = "1.95"
license = "MIT"

# Seules les dépendances utilisées à ce jalon. Chaque jalon ajoute les siennes,
# avec la version vérifiée à ce moment-là.
[workspace.dependencies]
domain = { path = "crates/domain" }
application = { path = "crates/application" }
infrastructure = { path = "crates/infrastructure" }
presentation = { path = "crates/presentation" }
# Versions liées : egui-winit 0.38 veut winit 0.30, egui-wgpu 0.38 veut wgpu 30.
# On les monte ensemble, jamais une seule.
egui = "0.38"
egui-winit = "0.38"
egui-wgpu = "0.38"
winit = "0.30"
wgpu = "30"
unicorns-ui = "0.6.1"
pollster = "1"
thiserror = "2"
anyhow = "1"
log = "0.4"
env_logger = "0.11"
rstest = "0.29"

[workspace.lints.rust]
unsafe_code = "forbid"

[workspace.lints.clippy]
all = { level = "warn", priority = -1 }
unwrap_used = "warn"

[profile.release]
opt-level = 3
lto = true
codegen-units = 1
strip = true
```

Note : `opt-level = 3` (et non `"s"` comme dictatingUnicorns) parce que le terminal vise la vitesse.

- [ ] **Step 2 : Créer les fichiers de dépôt**

`.gitignore` :
```
/target
```

`.gitattributes` :
```
* text=auto eol=lf
*.png binary
*.ico binary
*.ttf binary
```

`clippy.toml` :
```toml
# Le brief n'interdit unwrap() que hors des tests.
allow-unwrap-in-tests = true
```

`LICENSE` : copier `../dictatingUnicorns/LICENSE` en remplaçant le nom du projet s'il y figure (licence MIT, comme le reste de la suite ; point ouvert du brief, à confirmer par Alexandre avant la première release).

```bash
rtk cp ../dictatingUnicorns/LICENSE LICENSE
```

- [ ] **Step 3 : Créer la crate `domain`**

`crates/domain/Cargo.toml` :
```toml
[package]
name = "domain"
description = "Types métier et règles pures de shellingUnicorns. Ne dépend que de std et thiserror."
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
publish = false

[dependencies]
thiserror.workspace = true

[dev-dependencies]
rstest.workspace = true

[lints]
workspace = true
```

`crates/domain/src/lib.rs` :
```rust
//! Domaine de shellingUnicorns : types métier et règles pures, sans I/O.
```

- [ ] **Step 4 : Créer la crate `application`**

`crates/application/Cargo.toml` :
```toml
[package]
name = "application"
description = "Cas d'usage et ports de shellingUnicorns. Ne dépend que du domaine."
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
publish = false

[dependencies]
domain.workspace = true

[lints]
workspace = true
```

`crates/application/src/lib.rs` :
```rust
//! Cas d'usage et ports (traits) de shellingUnicorns. Les ports arrivent au
//! jalon 2 (voir docs/BRIEF.md).
```

- [ ] **Step 5 : Créer la crate `infrastructure`**

`crates/infrastructure/Cargo.toml` :
```toml
[package]
name = "infrastructure"
description = "Adaptateurs de shellingUnicorns : PTY, émulation VT, configuration, mises à jour."
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
publish = false

[dependencies]
domain.workspace = true
application.workspace = true

[lints]
workspace = true
```

`crates/infrastructure/src/lib.rs` :
```rust
//! Adaptateurs des ports de l'application. Le premier (session locale
//! alacritty_terminal + portable-pty) arrive au jalon 3.
```

- [ ] **Step 6 : Créer la crate `presentation` (provisoire)**

`crates/presentation/Cargo.toml` :
```toml
[package]
name = "presentation"
description = "Fenêtre de shellingUnicorns : boucle winit, rendu wgpu, interface egui + unicorns-ui."
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
publish = false

[dependencies]
domain.workspace = true
application.workspace = true
egui.workspace = true
egui-winit.workspace = true
egui-wgpu.workspace = true
winit.workspace = true
wgpu.workspace = true
unicorns-ui.workspace = true
pollster.workspace = true
thiserror.workspace = true
log.workspace = true

[lints]
workspace = true
```

`crates/presentation/src/lib.rs` (provisoire, remplacé à la Task 6) :
```rust
//! Fenêtre de shellingUnicorns.
```

- [ ] **Step 7 : Créer la crate `app`**

`crates/app/Cargo.toml` :
```toml
[package]
name = "app"
description = "shellingUnicorns : un terminal rapide et léger. Composition root."
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
publish = false

[[bin]]
name = "shelling-unicorns"
path = "src/main.rs"

[dependencies]
domain.workspace = true
application.workspace = true
infrastructure.workspace = true
presentation.workspace = true
anyhow.workspace = true
log.workspace = true
env_logger.workspace = true

[lints]
workspace = true
```

`crates/app/src/main.rs` (provisoire, remplacé à la Task 7) :
```rust
fn main() {}
```

- [ ] **Step 8 : Vérifier que tout compile**

Run: `rtk cargo build --workspace`
Expected: `Finished` sans erreur (le premier build télécharge et compile wgpu : plusieurs minutes). Si cargo signale qu'une version n'existe pas, s'arrêter et demander (consigne du CLAUDE.md).

- [ ] **Step 9 : Commit**

```bash
rtk git add Cargo.toml Cargo.lock .gitignore .gitattributes clippy.toml LICENSE crates
rtk git commit -m "chore: workspace à cinq crates (jalon 1)"
```

---

### Task 2 : `GridSize::fit` dans le domaine (TDD)

Combien de colonnes et de lignes de texte tiennent dans une surface, pour une taille de cellule donnée. Le jalon 3 s'en servira pour dimensionner le PTY ; dès ce jalon, la fenêtre l'affiche. Règles : on arrondit vers le bas, il y a toujours au moins 1 × 1, on plafonne à `u16::MAX`, et une entrée invalide (négative, nulle, NaN, infinie) donne 1.

**Files:**
- Create: `crates/domain/src/grid.rs`
- Modify: `crates/domain/src/lib.rs`

- [ ] **Step 1 : Écrire les tests qui échouent**

`crates/domain/src/grid.rs` :
```rust
//! Taille de la grille de texte : combien de cellules tiennent dans une surface.

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    const CELL: CellSize = CellSize {
        width: 9.0,
        height: 18.0,
    };

    #[rstest]
    #[case::exact(720.0, 432.0, 80, 24)]
    #[case::arrondi_vers_le_bas(725.0, 449.9, 80, 24)]
    #[case::une_cellule(9.0, 18.0, 1, 1)]
    #[case::plus_petit_qu_une_cellule(5.0, 5.0, 1, 1)]
    #[case::surface_vide(0.0, 0.0, 1, 1)]
    #[case::surface_negative(-100.0, -50.0, 1, 1)]
    #[case::nan(f32::NAN, f32::NAN, 1, 1)]
    #[case::infini(f32::INFINITY, f32::INFINITY, 1, 1)]
    #[case::plafond(1.0e9, 1.0e9, u16::MAX, u16::MAX)]
    fn fit_compte_les_cellules_entieres(
        #[case] width: f32,
        #[case] height: f32,
        #[case] cols: u16,
        #[case] rows: u16,
    ) {
        assert_eq!(
            GridSize::fit(width, height, CELL),
            GridSize { cols, rows }
        );
    }

    #[rstest]
    #[case::largeur_nulle(CellSize { width: 0.0, height: 18.0 })]
    #[case::hauteur_negative(CellSize { width: 9.0, height: -1.0 })]
    #[case::nan(CellSize { width: f32::NAN, height: f32::NAN })]
    fn une_cellule_invalide_donne_une_grille_minimale(#[case] cell: CellSize) {
        assert_eq!(GridSize::fit(720.0, 432.0, cell), GridSize::MIN);
    }

    #[test]
    fn la_grille_minimale_fait_une_cellule() {
        assert_eq!(GridSize::MIN, GridSize { cols: 1, rows: 1 });
    }
}
```

`crates/domain/src/lib.rs` :
```rust
//! Domaine de shellingUnicorns : types métier et règles pures, sans I/O.

pub mod grid;
```

- [ ] **Step 2 : Lancer les tests pour les voir échouer**

Run: `rtk cargo test -p domain`
Expected: FAIL à la compilation, `cannot find type 'CellSize'` et `failed to resolve: use of undeclared type 'GridSize'`.

- [ ] **Step 3 : Écrire l'implémentation minimale**

Ajouter en tête de `crates/domain/src/grid.rs`, après le commentaire de module et avant `#[cfg(test)]` :
```rust
/// Taille d'une cellule de texte, dans l'unité de la surface (points ou pixels).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellSize {
    pub width: f32,
    pub height: f32,
}

/// Nombre de colonnes et de lignes de la grille, toujours au moins 1 × 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridSize {
    pub cols: u16,
    pub rows: u16,
}

impl GridSize {
    /// La plus petite grille : une cellule.
    pub const MIN: Self = Self { cols: 1, rows: 1 };

    /// Les cellules entières qui tiennent dans `width` × `height`, arrondies
    /// vers le bas, au moins 1 et au plus `u16::MAX` par axe. Une entrée
    /// invalide (négative, nulle, NaN, infinie) compte pour 1.
    pub fn fit(width: f32, height: f32, cell: CellSize) -> Self {
        Self {
            cols: count(width, cell.width),
            rows: count(height, cell.height),
        }
    }
}

/// Combien de `size` entiers tiennent dans `available`, entre 1 et `u16::MAX`.
fn count(available: f32, size: f32) -> u16 {
    if !available.is_finite() || !size.is_finite() || size <= 0.0 {
        return 1;
    }
    let n = (available / size).floor();
    if n < 1.0 {
        1
    } else if n >= f32::from(u16::MAX) {
        u16::MAX
    } else {
        // 1 <= n < u16::MAX : la conversion est exacte.
        n as u16
    }
}
```

- [ ] **Step 4 : Lancer les tests pour les voir passer**

Run: `rtk cargo test -p domain`
Expected: PASS, 13 tests (9 + 3 + 1).

- [ ] **Step 5 : Commit**

```bash
rtk git add crates/domain
rtk git commit -m "feat(domain): GridSize::fit, la taille de la grille de texte"
```

---

### Task 3 : Règle de dépendance des couches

**Files:**
- Create: `scripts/check-architecture.sh`

- [ ] **Step 1 : Écrire le script**

`scripts/check-architecture.sh` (repris de dictatingUnicorns, listes adaptées au terminal) :
```bash
#!/usr/bin/env bash
# La règle de dépendance de la clean architecture, vérifiée depuis cargo
# metadata : chaque couche ne dépend que des crates listées pour elle
# (dépendances normales ; les dev-dependencies comme rstest sont libres).
#
#   domain          -> thiserror
#   application     -> domain, crossbeam-channel, thiserror
#   infrastructure  -> application, domain + toute crate externe
#   presentation    -> application, domain + winit, wgpu, egui et le kit
#   app             -> tout (composition root)
#
# Usage : bash scripts/check-architecture.sh
set -euo pipefail

cd "$(dirname "$0")/.."

metadata=$(cargo metadata --format-version 1 --no-deps)

PYTHON=$(command -v python3 || command -v python) || {
  echo "::error::python est requis pour lire cargo metadata"; exit 1; }

# Dépendances normales d'un paquet du workspace, une par ligne. Échoue si le
# paquet n'existe pas : une faute de frappe ne peut pas faire passer la règle.
deps_of() {
  "$PYTHON" -c '
import json, sys
name = sys.argv[1]
meta = json.load(sys.stdin)
pkgs = [p for p in meta["packages"] if p["name"] == name]
if not pkgs:
    sys.exit("crate introuvable : " + name)
for d in pkgs[0]["dependencies"]:
    if d.get("kind") is None:
        print(d["name"])
' "$1" <<<"$metadata"
}

status=0

# check <crate> <autorisées...> : échoue si la crate dépend d'autre chose.
check() {
  local crate=$1; shift
  local deps dep
  deps=$(deps_of "$crate" | tr -d '\r')
  while read -r dep; do
    [[ -z "$dep" ]] && continue
    local ok=0 allowed
    for allowed in "$@"; do
      [[ "$dep" == "$allowed" ]] && ok=1
    done
    if [[ $ok -eq 0 ]]; then
      echo "::error::$crate ne doit pas dépendre de $dep (autorisé : $*)"
      status=1
    fi
  done <<<"$deps"
}

# deny <crate> <interdites...> : échoue si la crate dépend de l'une d'elles.
deny() {
  local crate=$1; shift
  local deps dep forbidden
  deps=$(deps_of "$crate" | tr -d '\r')
  while read -r dep; do
    for forbidden in "$@"; do
      if [[ "$dep" == "$forbidden" ]]; then
        echo "::error::$crate ne doit pas dépendre de $dep"
        status=1
      fi
    done
  done <<<"$deps"
}

check domain thiserror
check application domain crossbeam-channel thiserror
check presentation application domain \
  egui egui-winit egui-wgpu egui-phosphor unicorns-ui winit wgpu pollster thiserror log
# L'infrastructure ne voit ni la fenêtre ni le GPU : la grille passe par
# GridBuffer (application), jamais par des types winit, wgpu ou egui.
deny infrastructure presentation app egui egui-winit egui-wgpu winit wgpu unicorns-ui

if [[ $status -eq 0 ]]; then
  echo "Architecture OK : les dépendances pointent vers le domaine."
fi
exit $status
```

- [ ] **Step 2 : Vérifier qu'il passe**

Run: `rtk bash scripts/check-architecture.sh`
Expected: `Architecture OK : les dépendances pointent vers le domaine.`

- [ ] **Step 3 : Vérifier qu'il échoue quand la règle est violée**

Ajouter temporairement `log.workspace = true` sous `[dependencies]` dans `crates/domain/Cargo.toml`, puis :

Run: `rtk bash scripts/check-architecture.sh; echo "exit=$?"`
Expected: `::error::domain ne doit pas dépendre de log (autorisé : thiserror)` et `exit=1`.

Retirer la ligne ajoutée, relancer : `Architecture OK`.

- [ ] **Step 4 : Rendre le script exécutable et commiter**

```bash
rtk git add scripts/check-architecture.sh
rtk git update-index --chmod=+x scripts/check-architecture.sh
rtk git commit -m "chore: règle de dépendance des couches"
```

---

### Task 4 : CI sur trois OS

**Files:**
- Create: `.github/workflows/ci.yml`

- [ ] **Step 1 : Écrire le workflow**

`.github/workflows/ci.yml` :
```yaml
name: CI

on:
  push:
    branches: [main, master]
  pull_request:
    branches: [main, master]

env:
  CARGO_TERM_COLOR: always
  RUST_BACKTRACE: 1

jobs:
  check:
    name: Check (${{ matrix.os }})
    runs-on: ${{ matrix.os }}
    strategy:
      fail-fast: false
      matrix:
        os: [ubuntu-latest, macos-latest, windows-latest]

    steps:
      - uses: actions/checkout@v5

      - name: Install Rust stable
        uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt, clippy

      - name: Cache cargo
        uses: Swatinem/rust-cache@v2

      - name: cargo fmt
        run: cargo fmt --all --check

      - name: cargo clippy
        run: cargo clippy --workspace --all-targets -- -D warnings

      - name: cargo test
        run: cargo test --workspace

  architecture:
    name: Architecture
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v5

      - name: Install Rust stable
        uses: dtolnay/rust-toolchain@stable

      # Chaque couche ne dépend que des crates autorisées (voir le script).
      - name: Dependency rule
        run: bash scripts/check-architecture.sh

  coverage:
    name: Domain coverage
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v5

      - name: Install Rust stable
        uses: dtolnay/rust-toolchain@stable
        with:
          components: llvm-tools-preview

      - name: Cache cargo
        uses: Swatinem/rust-cache@v2

      - name: Install cargo-llvm-cov
        uses: taiki-e/install-action@cargo-llvm-cov

      # Le brief demande plus de 90 % des lignes du domaine. Ne jamais
      # baisser ce seuil pour faire passer un changement.
      - name: Coverage
        run: cargo llvm-cov -p domain --fail-under-lines 90 --summary-only
```

Pas d'installation de paquets système sous Linux : winit charge X11, Wayland et xkbcommon dynamiquement. Si le job Ubuntu échoue sur une bibliothèque système manquante, ajouter une étape `sudo apt-get install -y <paquet>` limitée à `runner.os == 'Linux'` et le noter dans le commit.

- [ ] **Step 2 : Commit**

```bash
rtk git add .github/workflows/ci.yml
rtk git commit -m "ci: fmt, clippy, tests sur trois OS, architecture, couverture du domaine"
```

---

### Task 5 : Le GPU (`gpu.rs`)

Instance, adaptateur, device et surface wgpu pour une fenêtre. Pas de test automatique : sans GPU en CI, ce code est vérifié en lançant l'app (Task 8).

**Files:**
- Create: `crates/presentation/src/gpu.rs`

- [ ] **Step 1 : Écrire `gpu.rs`**

```rust
//! Le GPU d'une fenêtre : instance, adaptateur, device et surface wgpu.

use std::sync::Arc;

use winit::window::Window;

/// Ce qui empêche d'obtenir un GPU pour la fenêtre.
#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    #[error("impossible de créer la surface de la fenêtre : {0}")]
    Surface(#[from] wgpu::CreateSurfaceError),
    #[error("aucun adaptateur GPU compatible : {0}")]
    Adapter(#[from] wgpu::RequestAdapterError),
    #[error("impossible d'ouvrir le device GPU : {0}")]
    Device(#[from] wgpu::RequestDeviceError),
    #[error("la surface n'est pas prise en charge par l'adaptateur")]
    Unsupported,
}

/// Le device et la surface configurée d'une fenêtre.
pub struct Gpu {
    pub surface: wgpu::Surface<'static>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
}

impl Gpu {
    /// Ouvre le GPU pour `window` et configure sa surface à la taille de la
    /// fenêtre. Mode de présentation : `Mailbox` si disponible (latence
    /// faible sans déchirure), sinon `Fifo` (toujours disponible).
    pub fn new(window: Arc<Window>) -> Result<Self, GpuError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::from_env_or_default());
        let size = window.inner_size();
        let surface = instance.create_surface(window)?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: false,
            compatible_surface: Some(&surface),
        }))?;
        log::info!("adaptateur GPU : {:?}", adapter.get_info());
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))?;

        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or(GpuError::Unsupported)?;
        let modes = surface.get_capabilities(&adapter).present_modes;
        config.present_mode = if modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::Fifo
        };
        config.desired_maximum_frame_latency = 1;
        surface.configure(&device, &config);

        Ok(Self {
            surface,
            device,
            queue,
            config,
        })
    }

    /// Reconfigure la surface après un redimensionnement. Une taille nulle
    /// (fenêtre réduite sous Windows) est ignorée.
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
    }

    /// L'image suivante de la surface, ou `None` s'il faut sauter cette
    /// image (fenêtre masquée, surface à reconfigurer, délai dépassé).
    pub fn acquire(&mut self) -> Option<wgpu::SurfaceTexture> {
        match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => Some(frame),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                // Utilisable tout de suite ; on reconfigure pour l'image suivante.
                self.surface.configure(&self.device, &self.config);
                Some(frame)
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                None
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => None,
            wgpu::CurrentSurfaceTexture::Validation => {
                log::error!("image de surface refusée par la validation wgpu");
                None
            }
        }
    }
}
```

Points à vérifier en compilant (Task 6, Step 3) : `Suboptimal` et `Success` portent la `SurfaceTexture`, les autres variantes n'ont pas de données. Si une variante a une forme différente dans wgpu 30.0.x, adapter le motif sans ajouter de `_ =>` (l'enum n'est pas `non_exhaustive` : un joker cacherait une variante future).

- [ ] **Step 2 : Pas de commit seul** — `gpu.rs` n'est pas encore déclaré dans `lib.rs` ; il est commité avec la Task 6.

---

### Task 6 : L'interface (`chrome.rs`), la boucle (`window.rs`) et `run()`

**Files:**
- Create: `crates/presentation/src/chrome.rs`
- Create: `crates/presentation/src/window.rs`
- Modify: `crates/presentation/src/lib.rs` (remplacement complet)

- [ ] **Step 1 : Écrire `chrome.rs`**

```rust
//! L'interface egui de la fenêtre : barre de titre unicorns-ui, zone
//! centrale (la grille du terminal au jalon 3) et bords de redimensionnement.

use domain::grid::{CellSize, GridSize};
use egui::{CursorIcon, Rect, ResizeDirection, RichText, Sense, ViewportCommand};
use unicorns_ui::title_bar::TitleBar;
use unicorns_ui::Palette;

/// Hauteur de la barre de titre, en points.
const TITLE_BAR_HEIGHT: f32 = 36.0;

/// Taille d'une cellule de la police par défaut, en points. Provisoire : au
/// jalon 3, elle viendra de la police chargée.
const CELL: CellSize = CellSize {
    width: 9.0,
    height: 18.0,
};

/// Épaisseur des bords qui redimensionnent la fenêtre sans cadre, en points.
const RESIZE_BORDER: f32 = 5.0;

/// Dessine une image de l'interface.
pub fn ui(ui: &mut egui::Ui) {
    let p = Palette::of(ui);
    egui::Panel::top("title bar")
        .frame(egui::Frame::NONE)
        .exact_size(TITLE_BAR_HEIGHT)
        .show_separator_line(false)
        .show(ui, |ui| {
            TitleBar::new(&p)
                .height(TITLE_BAR_HEIGHT)
                .show(ui, |ui| ui.label(RichText::new("shellingUnicorns").strong()));
        });
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ui, |ui| {
            let available = ui.available_size();
            let grid = GridSize::fit(available.x, available.y, CELL);
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new(format!("{} × {}", grid.cols, grid.rows)).weak());
            });
        });
    resize_borders(ui);
}

/// Zones invisibles le long des bords et des coins : glisser l'une d'elles
/// redimensionne la fenêtre (winit, via egui-winit). Rien quand la fenêtre
/// est agrandie.
fn resize_borders(ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let r = ctx.content_rect();
    let b = RESIZE_BORDER;
    let zones = [
        (
            Rect::from_min_max(r.left_top(), r.left_top() + egui::vec2(b, b)),
            ResizeDirection::NorthWest,
            CursorIcon::ResizeNorthWest,
        ),
        (
            Rect::from_min_max(r.right_top() - egui::vec2(b, 0.0), r.right_top() + egui::vec2(0.0, b)),
            ResizeDirection::NorthEast,
            CursorIcon::ResizeNorthEast,
        ),
        (
            Rect::from_min_max(r.left_bottom() - egui::vec2(0.0, b), r.left_bottom() + egui::vec2(b, 0.0)),
            ResizeDirection::SouthWest,
            CursorIcon::ResizeSouthWest,
        ),
        (
            Rect::from_min_max(r.right_bottom() - egui::vec2(b, b), r.right_bottom()),
            ResizeDirection::SouthEast,
            CursorIcon::ResizeSouthEast,
        ),
        (
            Rect::from_min_max(r.left_top() + egui::vec2(b, 0.0), r.right_top() + egui::vec2(-b, b)),
            ResizeDirection::North,
            CursorIcon::ResizeNorth,
        ),
        (
            Rect::from_min_max(r.left_bottom() + egui::vec2(b, -b), r.right_bottom() - egui::vec2(b, 0.0)),
            ResizeDirection::South,
            CursorIcon::ResizeSouth,
        ),
        (
            Rect::from_min_max(r.left_top() + egui::vec2(0.0, b), r.left_bottom() + egui::vec2(b, -b)),
            ResizeDirection::West,
            CursorIcon::ResizeWest,
        ),
        (
            Rect::from_min_max(r.right_top() + egui::vec2(-b, b), r.right_bottom() - egui::vec2(0.0, b)),
            ResizeDirection::East,
            CursorIcon::ResizeEast,
        ),
    ];
    for (rect, direction, cursor) in zones {
        let id = egui::Id::new(("resize border", format!("{direction:?}")));
        let response = ui.interact(rect, id, Sense::drag()).on_hover_cursor(cursor);
        if response.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}
```

Si `ResizeDirection` ne dérive pas `Hash` (vérifier à la compilation), garder l'`Id` construit avec `format!("{direction:?}")` comme ci-dessus ; s'il dérive `Hash`, on peut le simplifier en `egui::Id::new(("resize border", direction))`.

- [ ] **Step 2 : Écrire `window.rs`**

```rust
//! La boucle winit : une fenêtre sans cadre, egui-winit pour les entrées,
//! egui-wgpu pour le dessin. On redessine seulement quand egui le demande.

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{ViewportEvent, ViewportId, ViewportInfo};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::{Window, WindowId};

use crate::gpu::Gpu;
use crate::{chrome, PresentationError};

/// Délai au-delà duquel egui ne demande en fait pas de nouvelle image.
const NO_REPAINT: Duration = Duration::from_secs(60 * 60);

/// L'application, avant et après la création de la fenêtre.
#[derive(Default)]
pub struct App {
    running: Option<Running>,
    next_repaint: Option<Instant>,
    /// La première erreur fatale, rendue par `run()` après la boucle.
    pub error: Option<PresentationError>,
}

/// La fenêtre ouverte et tout ce qui la dessine.
struct Running {
    window: Arc<Window>,
    gpu: Gpu,
    egui: egui_winit::State,
    renderer: egui_wgpu::Renderer,
    viewport: ViewportInfo,
}

/// Ce qu'une image demande à la boucle.
struct FrameOutcome {
    close: bool,
    repaint_delay: Duration,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.running.is_some() {
            return;
        }
        match Running::open(event_loop) {
            Ok(running) => {
                running.window.request_redraw();
                self.running = Some(running);
            }
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(running) = self.running.as_mut() else {
            return;
        };
        let response = running.egui.on_window_event(&running.window, &event);
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                running.gpu.resize(size.width, size.height);
                running.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let outcome = running.frame();
                if outcome.close {
                    event_loop.exit();
                    return;
                }
                self.next_repaint = if outcome.repaint_delay.is_zero() {
                    running.window.request_redraw();
                    None
                } else if outcome.repaint_delay < NO_REPAINT {
                    Some(Instant::now() + outcome.repaint_delay)
                } else {
                    None
                };
            }
            _ => {}
        }
        if response.repaint {
            running.window.request_redraw();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        match (self.next_repaint, self.running.as_ref()) {
            (Some(at), Some(running)) if Instant::now() >= at => {
                self.next_repaint = None;
                running.window.request_redraw();
                event_loop.set_control_flow(ControlFlow::Wait);
            }
            (Some(at), Some(_)) => event_loop.set_control_flow(ControlFlow::WaitUntil(at)),
            _ => event_loop.set_control_flow(ControlFlow::Wait),
        }
    }
}

impl Running {
    /// Crée la fenêtre sans cadre, son GPU et l'état egui, avec le look
    /// unicorns-ui.
    fn open(event_loop: &ActiveEventLoop) -> Result<Self, PresentationError> {
        let attributes = Window::default_attributes()
            .with_title("shellingUnicorns")
            .with_decorations(false)
            .with_inner_size(LogicalSize::new(960.0, 600.0))
            .with_min_inner_size(LogicalSize::new(400.0, 240.0));
        let window = Arc::new(event_loop.create_window(attributes)?);
        let gpu = Gpu::new(Arc::clone(&window))?;

        let ctx = egui::Context::default();
        unicorns_ui::install(
            &ctx,
            &unicorns_ui::Palettes::family(),
            egui::ThemePreference::System,
        );
        let max_texture_side = gpu.device.limits().max_texture_dimension_2d as usize;
        let egui = egui_winit::State::new(
            ctx,
            ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(max_texture_side),
        );
        let renderer = egui_wgpu::Renderer::new(
            &gpu.device,
            gpu.config.format,
            egui_wgpu::RendererOptions::default(),
        );
        let mut viewport = ViewportInfo::default();
        egui_winit::update_viewport_info(&mut viewport, egui.egui_ctx(), &window, true);

        Ok(Self {
            window,
            gpu,
            egui,
            renderer,
            viewport,
        })
    }

    /// Fait tourner egui une fois, applique ses commandes de fenêtre
    /// (déplacer, agrandir, fermer, redimensionner) et dessine l'image.
    fn frame(&mut self) -> FrameOutcome {
        let ctx = self.egui.egui_ctx().clone();
        egui_winit::update_viewport_info(&mut self.viewport, &ctx, &self.window, false);
        let mut input = self.egui.take_egui_input(&self.window);
        input.viewports.insert(ViewportId::ROOT, self.viewport.clone());

        let output = ctx.run_ui(input, chrome::ui);
        self.egui
            .handle_platform_output(&self.window, output.platform_output);

        let mut viewport_output = output.viewport_output;
        let (commands, repaint_delay) = viewport_output
            .remove(&ViewportId::ROOT)
            .map(|v| (v.commands, v.repaint_delay))
            .unwrap_or_default();
        let mut actions = Vec::new();
        egui_winit::process_viewport_commands(
            &ctx,
            &mut self.viewport,
            commands,
            &self.window,
            &mut actions,
        );
        let close = self
            .viewport
            .events
            .iter()
            .any(|event| matches!(event, ViewportEvent::Close));
        self.viewport.events.clear();

        let pixels_per_point = output.pixels_per_point;
        let primitives = ctx.tessellate(output.shapes, pixels_per_point);
        self.paint(&output.textures_delta, &primitives, pixels_per_point);

        FrameOutcome {
            close,
            repaint_delay,
        }
    }

    /// Envoie les textures et les triangles d'egui au GPU et présente l'image.
    fn paint(
        &mut self,
        textures: &egui::TexturesDelta,
        primitives: &[egui::ClippedPrimitive],
        pixels_per_point: f32,
    ) {
        let Some(frame) = self.gpu.acquire() else {
            return;
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.gpu.config.width, self.gpu.config.height],
            pixels_per_point,
        };

        for (id, delta) in &textures.set {
            self.renderer
                .update_texture(&self.gpu.device, &self.gpu.queue, *id, delta);
        }
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("image"),
            });
        let egui_commands = self.renderer.update_buffers(
            &self.gpu.device,
            &self.gpu.queue,
            &mut encoder,
            primitives,
            &screen,
        );
        {
            // Au jalon 3, la grille du terminal sera dessinée dans cette même
            // passe, avant egui.
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                })
                .forget_lifetime();
            self.renderer.render(&mut pass, primitives, &screen);
        }
        self.gpu
            .queue
            .submit(egui_commands.into_iter().chain([encoder.finish()]));
        self.window.pre_present_notify();
        frame.present();

        for id in &textures.free {
            self.renderer.free_texture(id);
        }
    }
}
```

- [ ] **Step 3 : Remplacer `lib.rs`**

`crates/presentation/src/lib.rs` :
```rust
//! Fenêtre de shellingUnicorns : boucle winit, rendu wgpu, interface egui +
//! unicorns-ui. Pas d'eframe : on garde la main sur la boucle et le GPU
//! (voir docs/BRIEF.md, « Choix techniques »).

mod chrome;
mod gpu;
mod window;

use winit::event_loop::{ControlFlow, EventLoop};

pub use gpu::GpuError;

/// Ce qui empêche la fenêtre de s'ouvrir ou de tourner.
#[derive(Debug, thiserror::Error)]
pub enum PresentationError {
    #[error("boucle d'événements : {0}")]
    EventLoop(#[from] winit::error::EventLoopError),
    #[error("création de la fenêtre : {0}")]
    Window(#[from] winit::error::OsError),
    #[error(transparent)]
    Gpu(#[from] GpuError),
}

/// Ouvre la fenêtre et rend la main quand elle est fermée.
pub fn run() -> Result<(), PresentationError> {
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = window::App::default();
    event_loop.run_app(&mut app)?;
    match app.error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}
```

- [ ] **Step 4 : Compiler et passer clippy**

Run: `rtk cargo clippy -p presentation --all-targets -- -D warnings`
Expected: aucun avertissement. En cas d'écart d'API (nom de variante, champ, signature) avec egui 0.38.1, egui-winit 0.38.1, egui-wgpu 0.38.1, winit 0.30.13 ou wgpu 30.0.x, lire la source de la crate dans `~/.cargo/registry/src/` et corriger l'appel sans changer le comportement décrit ; noter l'écart dans le message de commit.

- [ ] **Step 5 : Commit**

```bash
rtk git add crates/presentation
rtk git commit -m "feat(presentation): fenêtre sans cadre, boucle winit + wgpu + egui"
```

---

### Task 7 : Le point d'entrée

**Files:**
- Modify: `crates/app/src/main.rs` (remplacement complet)

- [ ] **Step 1 : Écrire `main.rs`**

```rust
//! shellingUnicorns : un terminal rapide et léger de la suite Unicorns.
//! Composition root : choisit les implémentations et lance la fenêtre.

// Pas de console noire derrière la fenêtre sous Windows, en release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    log::info!("shellingUnicorns {}", env!("CARGO_PKG_VERSION"));
    presentation::run()?;
    Ok(())
}
```

- [ ] **Step 2 : Compiler**

Run: `rtk cargo build --workspace`
Expected: `Finished` sans avertissement.

- [ ] **Step 3 : Commit**

```bash
rtk git add crates/app/src/main.rs
rtk git commit -m "feat(app): point d'entrée qui ouvre la fenêtre"
```

---

### Task 8 : Vérification de fin de jalon

- [ ] **Step 1 : Lancer l'app et vérifier à la main**

Run: `rtk cargo run -p app`

Vérifier, et noter le résultat de chaque point :
1. Une fenêtre de 960 × 600 s'ouvre sans cadre du système, avec la barre de titre en dégradé `unicorns-ui` et « shellingUnicorns » à gauche.
2. Le centre affiche la taille de grille, environ `106 × 31` à 100 % d'échelle (960 / 9 et (600 − 36) / 18) ; elle change quand on redimensionne.
3. Glisser la barre de titre déplace la fenêtre ; un double-clic l'agrandit puis la restaure.
4. Les boutons réduire, agrandir et fermer marchent ; fermer quitte le processus.
5. Les bords et les coins redimensionnent la fenêtre, avec le bon curseur ; pas de taille sous 400 × 240.
6. Au repos, le processus ne consomme presque pas de CPU (gestionnaire des tâches) : aucune image dessinée sans raison.
7. Le journal affiche l'adaptateur GPU choisi.

- [ ] **Step 2 : Lancer toutes les vérifications**

Run:
```bash
rtk cargo fmt --all --check
rtk cargo clippy --workspace --all-targets -- -D warnings
rtk cargo test --workspace
rtk bash scripts/check-architecture.sh
```
Expected: tout passe ; 13 tests dans `domain`.

- [ ] **Step 3 : Commit éventuel des corrections de format**

Si `cargo fmt --all --check` a échoué : `rtk cargo fmt --all`, relancer le Step 2, puis :
```bash
rtk git add -A
rtk git commit -m "style: cargo fmt"
```

- [ ] **Step 4 : S'arrêter pour validation**

Résumer à Alexandre : ce qui est fait, la sortie des tests, les points manuels vérifiés sur Windows, et rappeler que la CI tourne au premier `git push` (le dépôt n'est pas encore poussé : demander avant de pousser). Ne pas commencer le jalon 2.
