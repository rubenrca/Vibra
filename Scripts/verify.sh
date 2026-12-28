#!/bin/zsh

set -euo pipefail

script_name=${0:A}
repo_root=${script_name:h:h}

cd "$repo_root"
cargo fmt --check
cargo test --locked
cargo test --locked --manifest-path third_party/block/Cargo.toml
cargo clippy --locked --all-targets --all-features -- -D warnings
python3 Scripts/test_release.py
plutil -lint Resources/Info.plist Resources/Vibra.entitlements
zsh -fn Resources/ShellIntegration/zsh/.zshenv
sh -n src/infrastructure/automation/vibra-codex.sh
sh -n src/infrastructure/automation/vibra-claude.sh
for script in Scripts/*.{sh,zsh}; do
  zsh -n "$script"
done
if command -v node >/dev/null && node -e 'process.exit(Number(process.versions.node.split(".")[0]) >= 18 ? 0 : 1)'; then
  node --test Scripts/test_visualize.mjs
fi
