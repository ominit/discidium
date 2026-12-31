#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
manifest=$(cargo metadata --locked --format-version 1 | jq -j '.packages[] | select(.name == "rune-media-av").manifest_path | gsub("\\\\"; "/")')
git -C "${manifest%/*}/../.." apply --verbose --ignore-whitespace "$here/rune-borderless-capture.patch"
