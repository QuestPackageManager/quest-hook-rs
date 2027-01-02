#!/bin/sh
# Downloads HarmonyX and MonoMod for `tests/mono_hooks.rs`. MonoMod 22 is what
# BepInEx 6.0.0-be.794 comes with, and 25 the one of newer versions of HarmonyX
# Usage: fetch_monomod.sh 22|25 <new directory>
set -e
case $1 in
22) packages="harmonyx/2.10.2/net45 monomod.runtimedetour/22.7.31.1/net452
    monomod.utils/22.7.31.1/net452 mono.cecil/0.11.4/net40" ;;
25) packages="harmonyx/2.16.1/net452 monomod.runtimedetour/25.3.6/net452
    monomod.core/1.3.6/net452 monomod.utils/25.0.14/net452
    monomod.backports/1.1.2/net452 monomod.ilhelpers/1.1.0/net452
    mono.cecil/0.11.6/net40" ;;
*) echo "usage: $0 22|25 <new directory>" >&2; exit 1 ;;
esac
mkdir "$2"
for package in $packages; do
    id=${package%%/*} framework=${package##*/}
    version=${package#*/} version=${version%/*}
    curl -sSfL -o "$2/$id.nupkg" \
        "https://api.nuget.org/v3-flatcontainer/$id/$version/$id.$version.nupkg"
    unzip -qoj "$2/$id.nupkg" "lib/$framework/*.dll" -d "$2"
    rm "$2/$id.nupkg"
done
