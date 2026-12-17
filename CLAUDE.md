# shellingUnicorns

Émulateur de terminal rapide et léger de la suite Unicorns. La spécification de
référence est `docs/BRIEF.md` : la lire en entier avant de travailler.

## Contraintes non négociables

- Rust, workspace Cargo en clean architecture : crates `domain`, `application`,
  `infrastructure`, `presentation`, `app` (composition root).
- `domain` ne dépend que de std et `thiserror`. `application` ne dépend que de
  `domain` (+ `crossbeam-channel`, `thiserror`). Les crates techniques
  (alacritty_terminal, portable-pty, russh, ureq…) seulement dans
  `infrastructure` ; winit, wgpu et egui seulement dans `presentation` (et
  `app`). Vérifié par `bash scripts/check-architecture.sh`.
- Pas d'eframe : boucle winit 0.30 + wgpu 30 + egui-winit / egui-wgpu 0.38 +
  `unicorns-ui` 0.6.1. Ces versions montent ensemble, jamais une seule.
- La grille du terminal est rendue par notre pipeline wgpu (atlas de glyphes,
  quads instanciés), egui seulement pour l'interface autour.
- Les types d'`alacritty_terminal` ne sortent pas d'`infrastructure` :
  la présentation ne voit que `GridBuffer`.

## Façon de travailler

- TDD sur le domaine : les tests avant le code, avec `rstest`.
- Pas de `unwrap()` hors tests. `cargo fmt`, `cargo clippy --workspace
  --all-targets -- -D warnings`, `cargo test --workspace` et
  `check-architecture.sh` verts à chaque fin de jalon.
- Un jalon à la fois (section « Plan de mise en œuvre » du brief), puis
  s'arrêter pour validation. Demander en cas d'ambiguïté ou si une version de
  crate a changé.
- Mises à jour, release et site : reprendre le code de dictatingUnicorns
  (`../dictatingUnicorns`) en changeant le nom.
- Commandes shell préfixées par `rtk` (voir le CLAUDE.md global).
