#!/bin/bash
# Один формат версии для всех задач CI. В GITHUB_OUTPUT допускается ровно
# одно значение с числовой версией, в том числе при сборке pull request.
set -euo pipefail

channel=$(sed -n 's/^[[:space:]]*channel[[:space:]]*=[[:space:]]*"\([^"]*\)".*$/\1/p' rust-toolchain.toml)
if [[ ! $channel =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo '::error file=rust-toolchain.toml::Укажите одну точную версию Rust.' >&2
  exit 1
fi
printf 'channel=%s\n' "$channel"
