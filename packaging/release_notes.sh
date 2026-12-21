#!/usr/bin/env bash
# Prints a release's notes: what to download, and the version's section of CHANGELOG.md.
#
#   packaging/release_notes.sh 0.1.0-beta.1
set -euo pipefail
cd "$(dirname "$0")/.."
version=$1
section=$(awk -v h="## $version" '$0 == h { on = 1; next } on && /^## / { exit } on' CHANGELOG.md)
[ -n "${section//[$'\n ']/}" ] || { echo "CHANGELOG.md has no section $version" >&2; exit 1; }
cat <<NOTES
| System | Download |
| --- | --- |
| Linux, x86-64 (glibc 2.35 or later: Ubuntu 22.04, Debian 12) | \`tayp-$version-linux-x86_64.zip\` |
| macOS 11 or later, Apple silicon and Intel (**not tried in a host yet**) | \`tayp-$version-macos-universal.zip\` |
| Windows 10 or later, x86-64 (**not tried in a host yet**) | \`tayp-$version-windows-x86_64.zip\` |

Tayp is a CLAP plugin: it needs a host that loads CLAP. \`INSTALL.txt\` in the archive says where it
goes. If you try it on macOS or Windows, please [say how it went](https://github.com/allthemalware/tayp/issues), good or bad.
$section
NOTES
