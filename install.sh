#!/bin/sh
# Installs Doom into ~/.doom/bin. Nothing outside that folder is changed, and nothing needs root.
#
#   curl -fsSL https://raw.githubusercontent.com/AnahatM/doom/main/install.sh | sh
#
# It takes the newest release for this computer and checks its SHA-256. If there is no release for it, it builds Doom
# from source with cargo. DOOM_VERSION=0.1.0 picks a version, and DOOM_HOME another folder.
set -eu

repo="https://github.com/AnahatM/doom"
home="${DOOM_HOME:-$HOME/.doom}"

say() { printf '%s\n' "$*"; }
fail() { printf 'install: %s\n' "$*" >&2; exit 1; }
has() { command -v "$1" >/dev/null 2>&1; }
get() { curl --proto '=https' --tlsv1.2 -fsSL --retry 2 --connect-timeout 15 "$@"; }

sum() {
  if has sha256sum; then sha256sum "$1" | cut -d ' ' -f 1
  elif has shasum; then shasum -a 256 "$1" | cut -d ' ' -f 1
  else fail "neither sha256sum nor shasum is here, so the download cannot be checked"; fi
}

put() {
  mkdir -p "$home/bin"
  # A new file and a rename, so that a running doom is not disturbed.
  cp "$1" "$home/bin/.doom.new"
  chmod 755 "$home/bin/.doom.new"
  "$home/bin/.doom.new" --version >/dev/null || fail "the program does not run on this computer"
  mv -f "$home/bin/.doom.new" "$home/bin/doom"
}

source_build() {
  has cargo && has git || fail "$1. To build it from source, install git and Rust (https://rustup.rs), and run this again"
  say "$1. Building from source, which takes about a minute."
  if [ -n "${DOOM_VERSION:-}" ]; then git clone -q --depth 1 --branch "v$DOOM_VERSION" "$repo" "$work/source"
  else git clone -q --depth 1 "$repo" "$work/source"; fi
  (cd "$work/source" && cargo build --release --locked --quiet) || fail "the build failed. It needs Rust 1.94 or later and a C compiler"
  put "$work/source/target/release/doom"
}

main() {
  has curl || fail "curl is not here"
  work=$(mktemp -d)
  trap 'rm -rf "$work"' EXIT
  trap 'exit 1' HUP INT TERM

  case "$(uname -s) $(uname -m)" in
    "Linux x86_64") target=x86_64-unknown-linux-gnu ;;
    "Linux aarch64" | "Linux arm64") target=aarch64-unknown-linux-gnu ;;
    "Darwin arm64") target=aarch64-apple-darwin ;;
    "Darwin x86_64") target=x86_64-apple-darwin ;;
    *) target="" ;;
  esac

  version="${DOOM_VERSION:-}"
  if [ -z "$version" ]; then
    # The address of the newest release ends in its tag.
    latest=$(get -o /dev/null -w '%{url_effective}' "$repo/releases/latest" 2>/dev/null || true)
    case "$latest" in */tag/v*) version="${latest##*/tag/v}" ;; esac
  fi
  case "$version" in *[!0-9A-Za-z.-]*) fail "'$version' is not a version" ;; esac

  name="doom-$version-$target"
  if [ -z "$target" ]; then source_build "There is no release for this kind of computer"
  elif [ -z "$version" ]; then source_build "There is no release yet"
  elif ! get -o "$work/$name.tar.gz" "$repo/releases/download/v$version/$name.tar.gz"; then source_build "Version $version has no download for this computer"
  else
    get -o "$work/sums" "$repo/releases/download/v$version/SHA256SUMS" || fail "the checksums could not be loaded"
    wanted=$(awk -v name="$name.tar.gz" '{ sub(/^\*/, "", $2) } $2 == name { print $1 }' "$work/sums")
    [ -n "$wanted" ] || fail "the release has no checksum for $name.tar.gz"
    [ "$(sum "$work/$name.tar.gz")" = "$wanted" ] || fail "the download is damaged or was changed: its checksum is wrong"
    # Only the one file that is needed leaves the archive.
    tar -xzf "$work/$name.tar.gz" -C "$work" "$name/doom" || fail "the archive does not hold the program"
    if [ ! -f "$work/$name/doom" ] || [ -L "$work/$name/doom" ]; then fail "the archive does not hold the program"; fi
    put "$work/$name/doom"
  fi

  say "Installed $("$home/bin/doom" --version) in $home/bin"
  case ":$PATH:" in
    *":$home/bin:"*) ;;
    *) say "Add it to your path:  export PATH=\"$home/bin:\$PATH\"" ;;
  esac
  say "Next:  doom new hello"
}

# In a function, so that a download that breaks off runs nothing.
main
