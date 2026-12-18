#!/usr/bin/env bash
# La règle de dépendance de la clean architecture, vérifiée depuis cargo
# metadata : chaque couche ne dépend que des crates listées pour elle
# (dépendances normales et build-dependencies ; les dev-dependencies comme
# rstest sont libres).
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

# Dépendances normales et de build d'un paquet du workspace, une par ligne. Échoue si le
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
    if d.get("kind") != "dev":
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

# deny_pattern <crate> <motifs...> : échoue si une dépendance correspond à l'un
# des motifs (glob bash, ex. egui*).
deny_pattern() {
  local crate=$1; shift
  local deps dep pattern
  deps=$(deps_of "$crate" | tr -d '\r')
  while read -r dep; do
    [[ -z "$dep" ]] && continue
    for pattern in "$@"; do
      # shellcheck disable=SC2053
      if [[ "$dep" == $pattern ]]; then
        echo "::error::$crate ne doit pas dépendre de $dep (motif interdit : $pattern)"
        status=1
      fi
    done
  done <<<"$deps"
}

check domain thiserror
check application domain crossbeam-channel thiserror
check presentation application domain \
  egui egui-winit egui-wgpu egui-phosphor unicorns-ui winit wgpu pollster thiserror log \
  swash etagere bytemuck
# L'infrastructure ne voit ni la fenêtre ni le GPU : la grille passe par
# GridBuffer (application), jamais par des types winit, wgpu ou egui.
deny_pattern infrastructure presentation app eframe unicorns-ui naga 'egui*' 'wgpu*' 'winit*'

if [[ $status -eq 0 ]]; then
  echo "Architecture OK : les dépendances pointent vers le domaine."
fi
exit $status
