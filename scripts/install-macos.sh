#!/usr/bin/env bash
set -euo pipefail

REPO="BagusSedana/VelocityDM"
APP_NAME="VelocityDM.app"
VERSION_TAG="${1:-}"

if [ "$(uname -s)" != "Darwin" ]; then
  echo "Error: This installer is only for macOS." >&2
  exit 1
fi

ARCH="$(uname -m)"
if [ "$ARCH" != "arm64" ]; then
  echo "Error: VelocityDM macOS builds currently require Apple Silicon (M1/M2/M3/M4). Detected: ${ARCH}" >&2
  exit 1
fi

echo "==> Checking VelocityDM release on GitHub..."

if [ -n "$VERSION_TAG" ]; then
  API_URL="https://api.github.com/repos/${REPO}/releases/tags/${VERSION_TAG}"
else
  API_URL="https://api.github.com/repos/${REPO}/releases/latest"
fi

RELEASE_JSON="$(curl -fsSL -H "Accept: application/vnd.github+json" "$API_URL" 2>/dev/null || true)"
TAG_NAME="$(printf '%s\n' "$RELEASE_JSON" | grep -Eo '"tag_name"[[:space:]]*:[[:space:]]*"[^"]+"' | head -n 1 | sed -E 's/.*"([^"]+)"$/\1/' || true)"
ASSET_URL="$(printf '%s\n' "$RELEASE_JSON" | grep -Eo 'https://[^"]*-macOS-AppleSilicon\.app\.tar\.gz' | head -n 1 || true)"

# Fallback if GitHub API is rate-limited on a shared network
if [ -z "$ASSET_URL" ]; then
  if [ -n "$VERSION_TAG" ]; then
    TAG_NAME="$VERSION_TAG"
  else
    FINAL_URL="$(curl -fsSL -o /dev/null -w '%{url_effective}' "https://github.com/${REPO}/releases/latest")"
    TAG_NAME="${FINAL_URL##*/}"
  fi
  if [ -z "$TAG_NAME" ] || [ "$TAG_NAME" = "latest" ]; then
    echo "Error: Could not resolve the latest VelocityDM release." >&2
    exit 1
  fi
  VER="${TAG_NAME#v}"
  ASSET_URL="https://github.com/${REPO}/releases/download/${TAG_NAME}/VelocityDM-${VER}-macOS-AppleSilicon.app.tar.gz"
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

ARCHIVE_PATH="${TMP_DIR}/VelocityDM.app.tar.gz"
echo "==> Downloading VelocityDM ${TAG_NAME} for macOS Apple Silicon (${ARCH})..."
curl -fL --progress-bar "$ASSET_URL" -o "$ARCHIVE_PATH"

echo "==> Extracting ${APP_NAME}..."
tar -xzf "$ARCHIVE_PATH" -C "$TMP_DIR"

if [ ! -d "${TMP_DIR}/${APP_NAME}" ]; then
  echo "Error: ${APP_NAME} was not found inside the downloaded archive." >&2
  exit 1
fi

if [ -w "/Applications" ]; then
  INSTALL_DIR="/Applications"
else
  INSTALL_DIR="${HOME}/Applications"
  mkdir -p "$INSTALL_DIR"
fi

TARGET_APP="${INSTALL_DIR}/${APP_NAME}"

if pgrep -x "VelocityDM" >/dev/null 2>&1 || pgrep -x "velocity-dm" >/dev/null 2>&1; then
  echo "==> Closing running VelocityDM..."
  pkill -x "VelocityDM" 2>/dev/null || true
  pkill -x "velocity-dm" 2>/dev/null || true
  sleep 1
fi

echo "==> Installing to ${TARGET_APP}..."
rm -rf "$TARGET_APP"
ditto "${TMP_DIR}/${APP_NAME}" "$TARGET_APP"

# Ensure zero quarantine attributes so macOS Sequoia/Tahoe Gatekeeper won't block launch
xattr -cr "$TARGET_APP" 2>/dev/null || true

echo "==> Done! Installed VelocityDM ${TAG_NAME} to ${TARGET_APP}"
echo "==> Launching VelocityDM..."
open "$TARGET_APP"
