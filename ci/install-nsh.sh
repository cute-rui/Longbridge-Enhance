#!/usr/bin/env bash
set -euo pipefail
case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) target=macos-arm64; digest=cc5d47a2b914517ccf87d1077562daf8c4f1849ae2bd5a885290642f1aa50678 ;;
  Darwin-x86_64) target=macos-x86_64; digest=c30785be36c32b79ab788fd0aa60a2b316a4bb188a43daf3311490b36f7835e3 ;;
  Linux-x86_64) target=linux-x86_64; digest=2db39dbf996459f477d34d7ab95e730ec4af1902965fd0b6cb9ea34bc1a18ed6 ;;
  *) exit 1 ;;
esac
cd "$RUNNER_TEMP"
curl -fsSL --retry 3 "https://github.com/longbridge/nsh/releases/download/v0.10.1/nsh-$target.tar.gz" -o nsh.tar.gz
echo "$digest  nsh.tar.gz" | shasum -a 256 -c -
mkdir -p nsh-bin
tar xzf nsh.tar.gz -C nsh-bin
dirname "$(find "$RUNNER_TEMP/nsh-bin" -type f -name nsh -print -quit)" >> "$GITHUB_PATH"
