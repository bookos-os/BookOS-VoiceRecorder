#!/usr/bin/env bash
set -euo pipefail
RAIZ="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP=bookos-voicerecorder
SALIDA="$RAIZ/../../Build/$APP"
TEMPORAL="$(mktemp -d)"
trap 'rm -rf "$TEMPORAL"' EXIT
cargo build --release --locked --manifest-path "$RAIZ/Cargo.toml"
# El paquete se prepara aparte; la compilación no instala ni reemplaza la app actual.
rpmbuild -bb "$RAIZ/$APP.spec" --define "_topdir $TEMPORAL" --define "raiz $RAIZ" --quiet
mkdir -p "$SALIDA"
rm -f "$SALIDA"/*.rpm
cp "$TEMPORAL"/RPMS/*/*.rpm "$SALIDA/"
ls "$SALIDA"/*.rpm
