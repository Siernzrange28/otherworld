#!/bin/sh
# Makes the files of a release in dist/.
#
#   scripts/build-release.sh                 All that this computer can build
#   scripts/build-release.sh linux-arm64     Only this one (or several)
#   scripts/build-release.sh sums            Only SHA256SUMS, over the archives that are in dist/
#
# No computer builds all of them. A Mac makes macos-universal, and a Linux computer with
# cargo-zigbuild makes the others. Copy the archives together in one dist/, and run "sums" there.
#
# The same source and the same Rust give the same archives: fixed times, sorted names, and no
# folder names of this computer inside.
set -eu

cd "$(dirname "$0")/.."
root=$(pwd)
dist="$root/dist"
all="macos-universal linux-x86_64 linux-arm64 windows-x86_64"
system=$(uname -s)

say() { printf '%s\n' "$*"; }
have() { command -v "$1" >/dev/null 2>&1; }
skip() {
  say "SKIPPED $name: $*"
  skipped="$skipped $name"
}

python=$(command -v python3 || command -v python) || {
  say "error: I need python3 to pack the archives." >&2
  exit 1
}
SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct 2>/dev/null || echo 1767225600)}
target_dir=${CARGO_TARGET_DIR:-$root/target}
cargo_home=${CARGO_HOME:-$HOME/.cargo}
RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$root=. --remap-path-prefix=$cargo_home=cargo"
CARGO_INCREMENTAL=0
export SOURCE_DATE_EPOCH RUSTFLAGS CARGO_INCREMENTAL

# has_target <triple>: Rust can build for it here.
has_target() {
  if have rustup; then
    rustup target list --installed 2>/dev/null | grep -qx "$1"
  else
    [ -d "$(rustc --print sysroot)/lib/rustlib/$1" ]
  fi
}

# compile <build|zigbuild> <triple>...
compile() {
  how=$1
  shift
  for triple in "$@"; do set -- "$@" --target "$triple"; shift; done
  cargo "$how" --release --locked --bins "$@"
}

# pack <archive> <file>...: with the papers, in a folder named like the archive.
pack() {
  archive=$1
  shift
  mkdir -p "$dist"
  "$python" -I - "$dist/$archive" "$@" README.md LICENSE NOTICE <<'END'
import gzip, io, os, sys, tarfile, time, zipfile

archive, files = sys.argv[1], sorted(sys.argv[2:], key=os.path.basename)
when = int(os.environ["SOURCE_DATE_EPOCH"])
folder = os.path.basename(archive).replace(".tar.gz", "").replace(".zip", "")
items = []
for path in files:
    name = os.path.basename(path)
    mode = 0o755 if name.startswith("otherworld") else 0o644
    with open(path, "rb") as f:
        items.append((folder + "/" + name, mode, f.read()))

if archive.endswith(".zip"):
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as z:
        for name, mode, data in items:
            info = zipfile.ZipInfo(name, time.gmtime(when)[:6])
            info.compress_type, info.create_system = zipfile.ZIP_DEFLATED, 3
            info.external_attr = (0o100000 | mode) << 16
            z.writestr(info, data)
else:
    plain = io.BytesIO()
    with tarfile.open(fileobj=plain, mode="w", format=tarfile.USTAR_FORMAT) as t:
        for name, mode, data in items:
            info = tarfile.TarInfo(name)
            info.size, info.mode, info.mtime = len(data), mode, when
            t.addfile(info, io.BytesIO(data))
    with open(archive, "wb") as f, gzip.GzipFile("", "wb", 9, f, when) as z:
        z.write(plain.getvalue())
END
  say "BUILT   $archive"
}

build_macos() {
  [ "$system" = Darwin ] || { skip "only a Mac can build it."; return; }
  for triple in x86_64-apple-darwin aarch64-apple-darwin; do
    has_target "$triple" || { skip "run: rustup target add $triple"; return; }
  done
  compile build x86_64-apple-darwin aarch64-apple-darwin
  both="$target_dir/macos-universal"
  mkdir -p "$both"
  lipo -create -output "$both/otherworld" \
    "$target_dir/x86_64-apple-darwin/release/otherworld" \
    "$target_dir/aarch64-apple-darwin/release/otherworld"
  # Macs with an Apple chip start nothing without a signature. This one needs no account.
  codesign --force --sign - --identifier otherworld "$both/otherworld"
  "$both/otherworld" --version
  pack "otherworld-$name.tar.gz" "$both/otherworld"
}

# build_linux <triple>: one file that needs nothing from the system it runs on.
build_linux() {
  has_target "$1" || { skip "run: rustup target add $1"; return; }
  if have cargo-zigbuild; then
    compile zigbuild "$1"
  elif [ "$system-$(uname -m)" = "Linux-${1%%-*}" ]; then
    compile build "$1"
  else
    skip "it needs cargo-zigbuild here."
    return
  fi
  pack "otherworld-$name.tar.gz" "$target_dir/$1/release/otherworld"
}

build_windows() {
  triple=x86_64-pc-windows-gnu
  case "$system" in
    MINGW* | MSYS* | CYGWIN*)
      triple=x86_64-pc-windows-msvc
      RUSTFLAGS="$RUSTFLAGS -C target-feature=+crt-static" # no extra download for the person
      how=build
      ;;
    *)
      how=
      if have cargo-zigbuild; then
        how=zigbuild
      elif have x86_64-w64-mingw32-gcc; then
        how=build
      fi
      ;;
  esac
  has_target "$triple" || { skip "run: rustup target add $triple"; return; }
  [ -n "$how" ] || { skip "it needs cargo-zigbuild or mingw-w64 here."; return; }
  compile "$how" "$triple"
  out="$target_dir/$triple/release"
  pack "otherworld-$name.zip" "$out/otherworld.exe" "$out/otherworldw.exe"
}

write_sums() {
  [ -d "$dist" ] || { say "error: there is no dist/ yet." >&2; exit 1; }
  cp install.sh install.ps1 "$dist/"
  (
    cd "$dist"
    LC_ALL=C
    export LC_ALL
    set -- otherworld-*.*
    [ -f "$1" ] || { say "error: there are no archives in dist/." >&2; exit 1; }
    if have sha256sum; then sha256sum "$@"; else shasum -a 256 "$@"; fi >SHA256SUMS
    say
    cat SHA256SUMS
  )
}

main() {
  skipped=
  wanted="$*"
  [ "$wanted" = sums ] && { write_sums; return; }
  for name in ${wanted:-$all}; do
    case "$name" in
      macos-universal) build_macos ;;
      linux-x86_64) build_linux x86_64-unknown-linux-musl ;;
      linux-arm64) build_linux aarch64-unknown-linux-musl ;;
      windows-x86_64) build_windows ;;
      *) say "error: I do not know $name. There is: $all" >&2; exit 1 ;;
    esac
  done
  write_sums
  if [ -n "$skipped" ]; then
    say "
Not built here:$skipped"
    # Somebody who asks for one by name must not think it is there.
    [ -z "$wanted" ] || exit 1
  fi
}

# On the last line, because sh reads a file while it runs and this takes minutes.
main "$@"
