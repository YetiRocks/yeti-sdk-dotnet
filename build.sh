#!/usr/bin/env bash
# Build the .NET binding end to end (YTC-520):
#   1. cargo build --release   → the yeti_sdk_dotnet cdylib (C ABI over the
#      shared yeti-sdk-client core)
#   2. dotnet pack             → the Yeti.Sdk NuGet package with the native lib
#      bundled under runtimes/<rid>/native, into ./local-nuget (NO publish)
#
# Mirrors yeti-sdk-uniffi/build.sh and the napi `npm run build`: one source,
# one build, no per-language drift.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$here"

echo "==> cargo build --release (cdylib)"
cargo build --release

echo "==> dotnet pack -> local-nuget"
dotnet pack csharp/Yeti.Sdk -c Release -o "$here/local-nuget"

echo "==> done. Package(s):"
ls -1 "$here/local-nuget"/*.nupkg
