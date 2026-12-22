#!/usr/bin/env bash
# Installs the rust-probe-panel privileged helper and its polkit policy.
#
# Build as your normal user first, then install as root:
#   cargo build --release --locked -p helper
#   sudo packaging/install-helper.sh
#
# This script never compiles, never calls sudo, and downloads or installs no
# packages. Re-running it is safe: the files are replaced with the same content.
set -euo pipefail
umask 022
PATH="/usr/sbin:/usr/bin:/sbin:/bin"
export PATH

readonly LIBEXEC_DIR="/usr/libexec/rust-probe-panel"
readonly HELPER_DEST="${LIBEXEC_DIR}/rust-probe-helper"
readonly POLICY_NAME="io.github.ericksousa32.rust-probe-panel.policy"
readonly POLICY_DIR="/usr/share/polkit-1/actions"
readonly POLICY_DEST="${POLICY_DIR}/${POLICY_NAME}"
readonly PKEXEC="/usr/bin/pkexec"

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
repo_dir="$(cd -- "${script_dir}/.." && pwd -P)"
helper_src="${1:-${repo_dir}/target/release/rust-probe-helper}"
policy_src="${script_dir}/polkit/${POLICY_NAME}"

die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

if [[ "$(id -u)" -ne 0 ]]; then
  cat >&2 <<EOF
This script must run as root. It does not compile or call sudo by itself.

1. Build as your normal user:
     cargo build --release --locked -p helper
2. Install as root:
     sudo packaging/install-helper.sh
EOF
  exit 1
fi

# Sources must be real files: a symlink could point anywhere.
[[ -f "${helper_src}" && ! -L "${helper_src}" && -x "${helper_src}" ]] \
  || die "helper binary not found or not executable: ${helper_src} (build it first, see the README)"
[[ -f "${policy_src}" && ! -L "${policy_src}" ]] \
  || die "polkit policy not found: ${policy_src}"

[[ -x "${PKEXEC}" ]] \
  || die "${PKEXEC} not found. Install polkit (pkexec) before installing the helper."

# Distros with an immutable /usr mount it read-only; fail with a clear reason.
if command -v findmnt >/dev/null 2>&1 \
  && findmnt -n -o OPTIONS -T /usr | tr ',' '\n' | grep -qx ro; then
  die "/usr is mounted read-only on this system, so the helper cannot be installed here."
fi

# Never follow a symlink in the destination path, including its parents.
for path in /usr /usr/libexec /usr/share /usr/share/polkit-1 \
  "${POLICY_DIR}" "${LIBEXEC_DIR}" "${HELPER_DEST}" "${POLICY_DEST}"; do
  [[ ! -L "${path}" ]] || die "refusing to install: ${path} is a symlink"
done

# The destination files must not be directories (install would fail halfway).
for path in "${HELPER_DEST}" "${POLICY_DEST}"; do
  [[ ! -d "${path}" ]] || die "refusing to install: ${path} is a directory"
done

# An existing folder that a non-root user could change is refused before any file
# is copied. The script does not fix it silently: its owner and mode must be corrected first.
for dir in "${POLICY_DIR}" "${LIBEXEC_DIR}"; do
  [[ -e "${dir}" ]] || continue
  [[ -d "${dir}" ]] \
    || die "${dir} exists and is not a folder. Rename or remove it, then run this script again. Nothing was installed."
  read -r owner group mode < <(stat -c '%U %G %a' -- "${dir}")
  if [[ "${owner}:${group}" != "root:root" ]] || (( (8#${mode} & 022) != 0 )); then
    die "${dir} is not safe (owner ${owner}:${group}, mode ${mode}). It must be owned by root:root and not writable by group or others. Fix it with: sudo chown root:root '${dir}' && sudo chmod 0755 '${dir}', then run this script again. Nothing was installed."
  fi
done

cat <<EOF
About to install:
  ${helper_src}
    -> ${HELPER_DEST} (owner root:root, mode 0755, not setuid)
  ${policy_src}
    -> ${POLICY_DEST} (owner root:root, mode 0644)
EOF

# Create only the folders that are missing. Existing system folders keep their
# owner and mode. The new folder gets mode 0755 explicitly, regardless of umask.
for dir in "${POLICY_DIR}" "${LIBEXEC_DIR}"; do
  if [[ ! -e "${dir}" ]]; then
    mkdir -p -- "${dir}"
    chown root:root -- "${dir}"
    chmod 0755 -- "${dir}"
  fi
done

# Policy first: the action must exist before the helper can be authorized.
install -o root -g root -m 0644 -- "${policy_src}" "${POLICY_DEST}"
install -o root -g root -m 0755 -- "${helper_src}" "${HELPER_DEST}"

# On SELinux systems, give the files the labels the policy expects.
if [[ -e /sys/fs/selinux ]] && command -v restorecon >/dev/null 2>&1; then
  restorecon -R -F -- "${LIBEXEC_DIR}" "${POLICY_DEST}"
fi

echo "Installed:"
stat -c '  %U:%G %a %n' -- "${LIBEXEC_DIR}" "${HELPER_DEST}" "${POLICY_DEST}"
echo "Done. Start the app as your normal user; the button stays disabled until this is installed."
