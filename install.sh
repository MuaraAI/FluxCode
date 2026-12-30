#!/usr/bin/env sh
set -eu

REPO="MuaraAI/FluxCode"
VERSION="${FLUXCODE_VERSION:-latest}"

log() {
  printf '%s\n' "$1"
}

die() {
  printf 'error: %s\n' "$1" >&2
  exit 1
}

command -v curl >/dev/null 2>&1 || die "curl is required"

OS="$(uname -s)"
ARCH="$(uname -m)"

case "$OS" in
  Linux)
    command -v tar >/dev/null 2>&1 || die "tar is required"
    case "$ARCH" in
      x86_64|amd64) ;;
      *) die "unsupported Linux architecture: $ARCH (currently x86_64 only)" ;;
    esac
    ;;
  Darwin)
    command -v hdiutil >/dev/null 2>&1 || die "hdiutil is required"
    case "$ARCH" in
      arm64|aarch64|x86_64) ;;
      *) die "unsupported macOS architecture: $ARCH" ;;
    esac
    ;;
  *)
    die "unsupported OS: $OS (use install.ps1 on Windows)"
    ;;
esac

resolve_latest_tag() {
  tag=""
  if resp="$(curl -fsSL "https://api.github.com/repos/$REPO/releases/latest" 2>/dev/null || true)"; then
    tag="$(printf '%s' "$resp" | sed -n 's/.*"tag_name":[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
  fi
  if [ -z "$tag" ]; then
    resp="$(curl -fsSL "https://api.github.com/repos/$REPO/releases?per_page=1")" \
      || die "failed to query latest release for $REPO"
    tag="$(printf '%s' "$resp" | sed -n 's/.*"tag_name":[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
  fi
  [ -n "$tag" ] || die "could not determine latest release tag"
  printf '%s' "$tag"
}

if [ "$VERSION" = "latest" ]; then
  TAG="$(resolve_latest_tag)"
else
  case "$VERSION" in
    v*|BuildDev-*) TAG="$VERSION" ;;
    *) TAG="v$VERSION" ;;
  esac
fi

BASE_URL="https://github.com/$REPO/releases/download/$TAG"

if [ "$OS" = "Linux" ]; then
  ASSET="FluxCode-${TAG}-linux-x64.tar.gz"
else
  ASSET="FluxCode-${TAG}-macos-universal.dmg"
fi

TMP_DIR="$(mktemp -d)"
MOUNT_DIR=""
cleanup() {
  if [ -n "$MOUNT_DIR" ] && [ -d "$MOUNT_DIR" ]; then
    hdiutil detach "$MOUNT_DIR" -quiet 2>/dev/null || true
  fi
  rm -rf "$TMP_DIR"
}
trap cleanup EXIT

log "Downloading $ASSET ($TAG)..."
curl -fsSL -o "$TMP_DIR/$ASSET" "$BASE_URL/$ASSET" \
  || die "failed to download $BASE_URL/$ASSET"

if curl -fsSL -o "$TMP_DIR/SHA256SUMS.txt" "$BASE_URL/SHA256SUMS.txt" 2>/dev/null; then
  EXPECTED="$(awk -v f="$ASSET" '$2 == f || $2 == "*"f { print $1; exit }' "$TMP_DIR/SHA256SUMS.txt")"
  if [ -n "$EXPECTED" ]; then
    if command -v sha256sum >/dev/null 2>&1; then
      ACTUAL="$(sha256sum "$TMP_DIR/$ASSET" | awk '{ print $1 }')"
    elif command -v shasum >/dev/null 2>&1; then
      ACTUAL="$(shasum -a 256 "$TMP_DIR/$ASSET" | awk '{ print $1 }')"
    else
      die "sha256sum or shasum is required to verify download integrity"
    fi
    [ "$ACTUAL" = "$EXPECTED" ] || die "checksum mismatch for $ASSET (expected $EXPECTED, got $ACTUAL)"
    log "SHA256 verified."
  fi
fi

if [ "$OS" = "Linux" ]; then
  tar -xzf "$TMP_DIR/$ASSET" -C "$TMP_DIR"
  PKG_DIR="$TMP_DIR/FluxCode-${TAG}-linux-x64"
  [ -x "$PKG_DIR/install.sh" ] || die "install.sh missing inside $ASSET"
  sh "$PKG_DIR/install.sh"
else
  MOUNT_DIR="$TMP_DIR/mnt"
  mkdir -p "$MOUNT_DIR"
  hdiutil attach "$TMP_DIR/$ASSET" -nobrowse -quiet -mountpoint "$MOUNT_DIR" \
    || die "failed to mount $ASSET"
  [ -d "$MOUNT_DIR/FluxCode.app" ] || die "FluxCode.app missing inside $ASSET"

  if [ -w "/Applications" ]; then
    APP_DIR="/Applications"
  else
    APP_DIR="$HOME/Applications"
    mkdir -p "$APP_DIR"
  fi
  APP_DEST="$APP_DIR/FluxCode.app"
  rm -rf "$APP_DEST"
  cp -R "$MOUNT_DIR/FluxCode.app" "$APP_DEST"
  xattr -dr com.apple.quarantine "$APP_DEST" 2>/dev/null || true
  hdiutil detach "$MOUNT_DIR" -quiet 2>/dev/null || true
  MOUNT_DIR=""

  log "Installed FluxCode to $APP_DEST"
  log "Done! Open FluxCode from Applications or Spotlight."
fi
