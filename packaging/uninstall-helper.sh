#!/usr/bin/env bash
# Removes the rust-probe-panel privileged helper and its polkit policy.
# Only these two files are removed, and the helper folder only if it is empty.
#
#   sudo packaging/uninstall-helper.sh
set -euo pipefail
umask 022
PATH="/usr/sbin:/usr/bin:/sbin:/bin"
export PATH

readonly LIBEXEC_DIR="/usr/libexec/rust-probe-panel"
readonly HELPER_DEST="${LIBEXEC_DIR}/rust-probe-helper"
readonly POLICY_DEST="/usr/share/polkit-1/actions/io.github.ericksousa32.rust-probe-panel.policy"

die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

if [[ "$(id -u)" -ne 0 ]]; then
  cat >&2 <<EOF
This script must run as root. It does not call sudo by itself.

  sudo "${0}"
EOF
  exit 1
fi

# Remove one regular file; refuse symlinks and directories, skip absent files.
remove_file() {
  local path="$1"
  if [[ -L "${path}" ]]; then
    die "refusing to remove symlink: ${path}"
  elif [[ -d "${path}" ]]; then
    die "refusing to remove directory: ${path}"
  elif [[ -f "${path}" ]]; then
    rm -f -- "${path}"
    echo "removed: ${path}"
  else
    echo "not present: ${path}"
  fi
}

# Check the folder before removing anything, so a refusal leaves no partial state.
if [[ -L "${LIBEXEC_DIR}" ]]; then
  die "refusing to touch symlink: ${LIBEXEC_DIR}"
fi

remove_file "${HELPER_DEST}"
remove_file "${POLICY_DEST}"

# rmdir only removes an empty directory; anything else is left in place.
if [[ -d "${LIBEXEC_DIR}" ]]; then
  if rmdir -- "${LIBEXEC_DIR}" 2>/dev/null; then
    echo "removed directory: ${LIBEXEC_DIR}"
  else
    echo "kept directory (not empty): ${LIBEXEC_DIR}"
  fi
fi

echo "Done."
