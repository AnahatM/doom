#!/bin/sh
# Installs Doom into ~/.doom/bin. Outside of that folder only the icons for its files are added, on Linux in
# ~/.local/share. Nothing needs root.
#
#   curl -fsSL https://raw.githubusercontent.com/doom-lang/doom/main/install.sh | sh
#
# It takes the newest release for this computer and checks its SHA-256. If the release has no download for this kind of
# computer, it builds the source of the same version with cargo. When something cannot be loaded or a checksum is wrong,
# it stops. DOOM_VERSION=0.2.0 picks a version, and DOOM_HOME another folder.
# DOOM_NO_ICONS=1 leaves the icons out, and "doom icons --remove" takes them back.
set -eu

repo="https://github.com/doom-lang/doom"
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
  # Never the newest state of the project, which nobody released.
  git clone -q --depth 1 --branch "v$version" "$repo" "$work/source" || fail "the source of version $version could not be loaded"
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
  [ -n "$version" ] || fail "the newest version could not be found. Look at your connection and try again, or set DOOM_VERSION"
  # Digits and dots, and perhaps a word such as -beta.1 behind them.
  case "$version" in *..* | *[!0-9A-Za-z.-]*) fail "'$version' is not a version" ;; esac
  printf '%s\n' "$version" | grep -Eqx '[0-9]+([.][0-9]+)*(-[0-9A-Za-z][0-9A-Za-z.-]*)?' || fail "'$version' is not a version"

  # The checksums say what a release holds. What is not in them was never there, and what is has to arrive as it is.
  get -o "$work/sums" "$repo/releases/download/v$version/SHA256SUMS" || fail "the checksums of version $version could not be loaded. Nothing was installed"
  name="doom-$version-$target"
  # The sums and names in it, whatever ends its lines. An error page or half a file has no line of a release.
  tr -d '\r' < "$work/sums" | awk -v start="doom-$version-" '
    { sub(/^\*/, "", $2) } length($1) == 64 && $1 !~ /[^0-9a-fA-F]/ && index($2, start) == 1 { print tolower($1), $2 }' > "$work/list"
  [ -s "$work/list" ] || fail "the checksums of version $version cannot be read. Nothing was installed"
  wanted=$(awk -v name="$name.tar.gz" '$2 == name { print $1 }' "$work/list")
  case "$wanted" in *[!0-9a-f]*) fail "the release has two checksums for $name.tar.gz. Nothing was installed" ;; esac
  if [ -z "$target" ] || [ -z "$wanted" ]; then source_build "Version $version has no download for this kind of computer"
  else
    get -o "$work/$name.tar.gz" "$repo/releases/download/v$version/$name.tar.gz" || fail "the download failed. Nothing was installed. Try again"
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
  # Doom is installed at this point, whatever happens here.
  if [ "${DOOM_NO_ICONS:-}" != 1 ]; then
    "$home/bin/doom" icons 2>/dev/null || say "The icons for its files could not be set. To see why:  $home/bin/doom icons"
  fi
  say "Next:  doom new hello"
}

# In a function, so that a download that breaks off runs nothing.
main
