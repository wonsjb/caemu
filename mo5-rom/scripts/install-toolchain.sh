#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
PREFIX="$ROOT_DIR/.toolchain"
SRC_DIR="$PREFIX/src"

LWTOOLS_VER="4.26"
CMOC_VER="0.1.102"
LWTOOLS_URL="http://www.lwtools.ca/releases/lwtools/lwtools-${LWTOOLS_VER}.tar.gz"
CMOC_URL="http://sarrazip.com/dev/cmoc-${CMOC_VER}.tar.gz"

mkdir -p "$PREFIX/bin" "$SRC_DIR"
export PATH="$PREFIX/bin:$PATH"

JOBS=1
if command -v nproc >/dev/null 2>&1; then
    JOBS="$(nproc)"
fi

if ! command -v lwasm >/dev/null 2>&1 || ! command -v lwlink >/dev/null 2>&1; then
    echo ">>> Downloading and building lwtools-${LWTOOLS_VER}..."
    curl -fsSL "$LWTOOLS_URL" -o "$SRC_DIR/lwtools-${LWTOOLS_VER}.tar.gz"
    rm -rf "$SRC_DIR/lwtools-${LWTOOLS_VER}"
    tar -xzf "$SRC_DIR/lwtools-${LWTOOLS_VER}.tar.gz" -C "$SRC_DIR"
    make -C "$SRC_DIR/lwtools-${LWTOOLS_VER}" -j"$JOBS"
    make -C "$SRC_DIR/lwtools-${LWTOOLS_VER}" install PREFIX="$PREFIX"
else
    echo ">>> lwasm/lwlink already installed in $PREFIX/bin"
fi

if ! command -v cmoc >/dev/null 2>&1; then
    echo ">>> Downloading and building cmoc-${CMOC_VER}..."
    curl -fsSL "$CMOC_URL" -o "$SRC_DIR/cmoc-${CMOC_VER}.tar.gz"
    rm -rf "$SRC_DIR/cmoc-${CMOC_VER}"
    tar -xzf "$SRC_DIR/cmoc-${CMOC_VER}.tar.gz" -C "$SRC_DIR"
    (
        cd "$SRC_DIR/cmoc-${CMOC_VER}"
        ./configure --prefix="$PREFIX"
        make -j"$JOBS"
        make install
    )
else
    echo ">>> cmoc already installed in $PREFIX/bin"
fi

echo ">>> Installed toolchain versions:"
lwasm --version
lwlink --version
cmoc --version
