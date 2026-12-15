#!/usr/bin/env bash
# Downloads and builds the reference decoders used by symphonia-check into test-corpus/tools/bin.
# Every source archive is pinned by SHA-256 in tools.lock. Idempotent: finished tools are skipped.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TOOLS="$HERE/tools"
DL="$TOOLS/download"
SRC="$TOOLS/src"
PREFIX="$TOOLS/prefix"
BIN="$TOOLS/bin"
JOBS="$(nproc)"
mkdir -p "$DL" "$SRC" "$PREFIX" "$BIN"

lock_field() { # name field-index
    awk -v n="$1" -v i="$2" '$1 == n { print $i }' "$HERE/tools.lock"
}

fetch() { # name -> prints the archive path
    local url sha file
    url="$(lock_field "$1" 2)"
    sha="$(lock_field "$1" 3)"
    file="$DL/$(basename "$url")"
    if [ ! -f "$file" ]; then
        curl -fsSL --retry 3 -o "$file.part" "$url"
        mv "$file.part" "$file"
    fi
    echo "$sha  $file" | sha256sum -c --quiet - >&2
    echo "$file"
}

unpack() { # name -> prints the source directory
    local archive dir
    archive="$(fetch "$1")"
    dir="$SRC/$(basename "$archive" | sed -E 's/\.tar\.(xz|gz|bz2)$//')"
    [ -d "$dir" ] || tar -xf "$archive" -C "$SRC"
    echo "$dir"
}

build() { # name configure-args...
    local name="$1"
    shift
    local stamp="$TOOLS/.built-$name"
    [ -f "$stamp" ] && return
    echo "== building $name" >&2
    local dir
    dir="$(unpack "$name")"
    (
        cd "$dir"
        PKG_CONFIG_PATH="$PREFIX/lib/pkgconfig" ./configure --prefix="$PREFIX" \
            --disable-shared --enable-static "$@" LDFLAGS="-static -L$PREFIX/lib" \
            CPPFLAGS="-I$PREFIX/include" >"$TOOLS/$name.log" 2>&1
        make -j"$JOBS" >>"$TOOLS/$name.log" 2>&1
        make install >>"$TOOLS/$name.log" 2>&1
    )
    touch "$stamp"
}

install_ffmpeg() {
    [ -x "$BIN/ffmpeg" ] && [ -x "$BIN/ffprobe" ] && return
    echo "== unpacking ffmpeg" >&2
    local archive
    archive="$(fetch ffmpeg)"
    tar -xf "$archive" -C "$SRC" --wildcards '*/bin/ffmpeg' '*/bin/ffprobe' --strip-components=2
    cp "$SRC/ffmpeg" "$SRC/ffprobe" "$BIN/"
}

all_present() {
    local tool
    for tool in ffmpeg ffprobe flac mpg123 oggdec; do
        [ -x "$BIN/$tool" ] || return 1
    done
}

if all_present; then
    echo "tools already in $BIN" >&2
    exit 0
fi

install_ffmpeg
build libogg
build libvorbis --with-ogg="$PREFIX"
build vorbis-tools --with-ogg="$PREFIX" --with-vorbis="$PREFIX" --without-flac --without-speex \
    --without-kate --disable-ogg123 --disable-oggenc --disable-ogginfo --disable-vcut \
    --disable-vorbiscomment --disable-nls
build flac --with-ogg="$PREFIX" --disable-doxygen-docs --disable-examples --disable-cpplibs \
    --disable-programmers-docs --disable-nls
build mpg123 --with-default-audio=dummy --with-audio=dummy --disable-network --disable-id3v2

cp "$PREFIX/bin/oggdec" "$PREFIX/bin/flac" "$PREFIX/bin/mpg123" "$BIN/"
echo "tools ready in $BIN" >&2
for tool in ffmpeg ffprobe flac mpg123 oggdec; do
    printf '%s: ' "$tool" >&2
    "$BIN/$tool" --version 2>&1 | head -1 >&2 || "$BIN/$tool" -version 2>&1 | head -1 >&2
done
