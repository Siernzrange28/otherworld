#!/bin/sh
# Installs Otherworld on macOS and Linux. Run it again to update.
# Everything is in main, called on the last line, so half a download does nothing.
set -eu

DOWNLOAD="https://github.com/Siernzrange28/otherworld/releases/latest/download"

usage() {
  cat <<END
Installs Otherworld on macOS and Linux. Run it again to update.

  curl -fsSL $DOWNLOAD/install.sh | sh
  curl -fsSL $DOWNLOAD/install.sh | sh -s -- --yes --name Studio

  --from-source   Build it with cargo, in a copy of the repository
  --no-setup      Only install the program, and ask nothing
  --help          Show this

All other options go to "otherworld setup", which asks its questions at the end.

  OTHERWORLD_PREFIX     The folder for the program (~/.local/bin)
  OTHERWORLD_BASE_URL   Another place to download from. file:// works too

It ends with 0 when all is done, 1 when it failed (an update is undone then), and 2 when the
program is installed and setup still needs your answers.
END
}

say() { printf '%s\n' "$*"; }

fail() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

have() { command -v "$1" >/dev/null 2>&1; }

# fetch <address> <file>
fetch() {
  case "$1" in
    file://*) cp "${1#file://}" "$2" ;;
    https://*)
      if have curl; then
        curl -fsSL --retry 2 --proto '=https' --proto-redir '=https' -o "$2" "$1"
      else
        wget -q -O "$2" "$1"
      fi
      ;;
    *) if have curl; then curl -fsSL -o "$2" "$1"; else wget -q -O "$2" "$1"; fi ;;
  esac
}

sha256_of() {
  if have sha256sum; then
    sha256sum "$1" | cut -d ' ' -f 1
  elif have shasum; then
    shasum -a 256 "$1" | cut -d ' ' -f 1
  elif have openssl; then
    openssl dgst -sha256 -r "$1" | cut -d ' ' -f 1
  fi
}

# The name of the ready-made program for this computer, in $target.
find_target() {
  chip=$(uname -m)
  case "$(uname -s) $chip" in
    Darwin*) target=macos-universal ;;
    "Linux x86_64" | "Linux amd64") target=linux-x86_64 ;;
    "Linux aarch64" | "Linux arm64") target=linux-arm64 ;;
    Linux*) fail "there is no ready program for this chip ($chip). Build it with --from-source." ;;
    MINGW* | MSYS* | CYGWIN*)
      fail "on Windows, run this in PowerShell: irm $base/install.ps1 | iex"
      ;;
    *) fail "there is no ready program for $(uname -s). Build it with --from-source." ;;
  esac
}

# Leaves the new program in $new, or stops.
download() {
  base="${OTHERWORLD_BASE_URL:-$DOWNLOAD}"
  base="${base%/}"
  case "$base" in
    */OWNER/*)
      fail "there is nothing to download yet.
In a copy of the repository, run: ./install.sh --from-source"
      ;;
  esac
  find_target
  file="otherworld-$target.tar.gz"
  have curl || have wget || fail "I need curl or wget to download."
  say "Downloading $file"
  fetch "$base/$file" "$tmp/$file" || fail "I could not download $base/$file. Nothing was changed."
  fetch "$base/SHA256SUMS" "$tmp/SHA256SUMS" ||
    fail "I could not download $base/SHA256SUMS, and without it I cannot check the file.
Nothing was changed."

  want=$(awk -v name="$file" '$2 == name || $2 == "*" name { print $1; exit }' "$tmp/SHA256SUMS")
  [ -n "$want" ] || fail "SHA256SUMS says nothing about $file, so I cannot check it.
Nothing was changed."
  got=$(sha256_of "$tmp/$file")
  [ -n "$got" ] || fail "I need sha256sum, shasum or openssl to check the file.
Nothing was changed."
  [ "$want" = "$got" ] || fail "$file is not the file that was released: its SHA-256 is wrong.
  expected $want
  got      $got
Nothing was changed. Try again, and if it stays like this, do not use it."

  tar -xzf "$tmp/$file" -C "$tmp" || fail "I could not unpack $file. Nothing was changed."
  new="$tmp/otherworld-$target/otherworld"
}

build() {
  root=$(cd "$(dirname "$0")" && pwd)
  grep -q '^name = "otherworld"' "$root/Cargo.toml" 2>/dev/null ||
    fail "--from-source needs a copy of the repository.
Get one with git clone, and run ./install.sh --from-source in it."
  have cargo || fail "I need cargo to build it. Get it from https://rustup.rs and try again."
  say "Building it with cargo"
  (cd "$root" && cargo build --release --locked --bin otherworld --target-dir "$tmp/target") ||
    fail "it does not build. Nothing was changed."
  new="$tmp/target/release/otherworld"
}

# Runs at every end. With 0, and with 2 (setup only needs answers), the new version stays. After
# anything else the program from before comes back.
clean_up() {
  code=$?
  trap - EXIT INT TERM HUP
  if [ "$code" = 0 ] || [ "$code" = 2 ]; then
    rm -f "$old"
  elif [ "$swapped" = yes ] || [ "$running" = yes ]; then
    [ "$swapped" = no ] || mv -f "$old" "$program"
    if [ "$running" = no ]; then
      say "The version from before is back." >&2
    elif "$program" restart >/dev/null 2>&1; then
      reopen
      say "The version from before is back, and it is running." >&2
    else
      say "The version from before is back, but it does not start. Try: \"$program\" start" >&2
    fi
  fi
  rm -rf "$tmp"
  rm -f "$program.new"
  exit "$code"
}

# Stopping it closes its window. A window that was opened by hand comes back by hand.
reopen() {
  case "$state" in
    *'"opens_on_spare_screen":true'*) ;;
    *'"world_is_open":true'*) "$program" open >/dev/null 2>&1 || true ;;
  esac
}

# Put $new in place. A program that is running goes on with the new version, or stays the old one.
install_it() {
  version=$("$new" --version 2>/dev/null) ||
    fail "the new program does not run on this computer. Nothing was changed."
  mkdir -p "$bin"
  cp "$new" "$program.new"
  chmod 755 "$program.new"
  if [ ! -f "$program" ]; then
    mv "$program.new" "$program"
    say "Installed $version in $bin"
    return
  fi

  before=$("$program" --version 2>/dev/null) || before="a broken one"
  if state=$("$program" status --json 2>/dev/null); then
    "$program" stop >/dev/null || fail "the running one does not stop. Nothing was changed."
    running=yes
  fi
  mv -f "$program" "$old"
  swapped=yes
  mv "$program.new" "$program"
  if [ "$running" = yes ]; then
    # Setup with the saved answers: it starts it, and waits until it works.
    why=$("$program" setup --yes 2>&1) || fail "the new version ($version) does not start here.
$why"
    reopen
  fi
  if [ "$before" = "$version" ]; then
    say "Installed $version again in $bin"
  else
    say "Updated $before to ${version#otherworld } in $bin"
  fi
}

path_advice() {
  case ":$PATH:" in *":$bin:"*) return ;; esac
  say "
Your terminal does not look in $bin yet. This changes that, from the next window on:"
  case "${SHELL:-}" in
    */zsh) say "  echo 'export PATH=\"$bin:\$PATH\"' >>~/.zshrc" ;;
    */fish) say "  fish_add_path \"$bin\"" ;;
    */bash)
      rc=.bashrc
      [ "$(uname -s)" = Darwin ] && rc=.bash_profile
      say "  echo 'export PATH=\"$bin:\$PATH\"' >>~/$rc"
      ;;
    *) say "  export PATH=\"$bin:\$PATH\"" ;;
  esac
  say
}

main() {
  from_source=no setup=yes running=no swapped=no state=
  left=$#
  while [ "$left" -gt 0 ]; do # take out our own options, keep the others in their order
    word=$1
    shift
    left=$((left - 1))
    case "$word" in
      --from-source) from_source=yes ;;
      --no-setup) setup=no ;;
      --help | -h)
        usage
        exit 0
        ;;
      *) set -- "$@" "$word" ;;
    esac
  done
  [ -z "${SUDO_USER:-}" ] || [ "$(id -u)" != 0 ] ||
    fail "run this as yourself, without sudo. It is for your own account."

  bin="${OTHERWORLD_PREFIX:-${OTHERWORLD_HOME:-$HOME}/.local/bin}"
  program="$bin/otherworld"
  old="$program.old"
  tmp=$(mktemp -d "${TMPDIR:-/tmp}/otherworld.XXXXXX")
  trap clean_up EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM HUP

  if [ "$from_source" = yes ]; then build; else download; fi
  install_it
  path_advice

  set_up=no
  case "$("$program" status --json 2>/dev/null || true)" in *'"set_up":true'*) set_up=yes ;; esac
  if [ "$setup" = no ]; then
    [ "$set_up" = yes ] || say "Set it up with: \"$program\" setup"
    exit 0
  fi
  if [ "$set_up" = yes ] && [ $# -eq 0 ]; then
    [ "$running" = yes ] && say "It is running again with your settings." && exit 0
    say "Your settings are still there. Start it with: \"$program\" start"
    exit 0
  fi

  # With "curl | sh" the keyboard is not our input, but the terminal is still there.
  if [ ! -t 0 ] && (exec </dev/tty) 2>/dev/null; then
    "$program" setup "$@" </dev/tty
  else
    "$program" setup "$@"
  fi
}

main "$@"
