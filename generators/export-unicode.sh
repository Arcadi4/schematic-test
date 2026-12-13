#!/usr/bin/env bash
# Isolated launcher: compiles ExportUnicode.java with Java 21 and runs it against
# genuine Litematica jars from a local HMCL install. The Java tool, not this
# script, writes the schematic. No downloads and no game launch.
set -euo pipefail

die() { printf 'export-unicode.sh: %s\n' "$*" >&2; exit 1; }

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
repo=$(cd "$here/.." && pwd -P)
src=$here/ExportUnicode.java
layout=$here/unicode.txt

verify=0 out=fixtures seen=0
for arg in "$@"; do
    case $arg in
        --verify) verify=1 ;;
        -*) die "unknown option: $arg" ;;
        *) [ "$seen" -eq 0 ] || die 'too many arguments'; out=$arg seen=1 ;;
    esac
done
[ -f "$src" ] && [ -f "$layout" ] || die 'ExportUnicode.java or unicode.txt missing'
case $out in /*) outdir=$out ;; *) outdir=$repo/$out ;; esac
[ ! -e "$outdir" ] || [ -d "$outdir" ] || die "not a directory: $outdir"
[ "$verify" -eq 1 ] || { [ ! -e "$outdir/unicode.litematic" ] && [ ! -L "$outdir/unicode.litematic" ]; } || die "refusing to overwrite: $outdir/unicode.litematic"

hmcl=${HMCL_DIR:-$HOME/Minecraft/HMCL}
[ -d "$hmcl/libraries" ] || die "HMCL not found: $hmcl"
hmcl=$(cd "$hmcl" && pwd -P)
archive=$hmcl/versions/1.19.4\ Fabric\ Archive.zip
[ -f "$archive" ] || die "archive not found: $archive"
jdk=${JAVA21_HOME:-$(/usr/libexec/java_home -v 21 2>/dev/null || true)}
[ -n "$jdk" ] || die 'Java 21 JDK not found (set JAVA21_HOME)'
[ -x "$jdk/bin/javac" ] && [ -x "$jdk/bin/java" ] || die "invalid JDK: $jdk"

tmp=$(mktemp -d "${TMPDIR:-/tmp}/export-unicode.XXXXXXXX")
tmp=$(cd "$tmp" && pwd -P)
trap 'rm -rf "$tmp"' EXIT

unzip -qq -j -d "$tmp" "$archive" \
    '1.19.4 Fabric/.fabric/remappedJars/minecraft-1.19.4-0.16.10/client-intermediary.jar' \
    '1.19.4 Fabric/mods/litematica-fabric-1.19.4-0.14.7.jar' \
    '1.19.4 Fabric/mods/malilib-fabric-1.19.4-0.15.4.jar' || die 'extracting jars failed'
unzip -qq -p "$archive" '1.19.4 Fabric/1.19.4 Fabric.json' > "$tmp/profile.json" || die 'reading profile failed'
jq -r '.libraries[].name' "$tmp/profile.json" > "$tmp/libs" || die 'parsing profile failed'
[ -s "$tmp/libs" ] || die 'profile has no libraries'

{
    printf '%s\n' "$tmp/client-intermediary.jar" \
        "$tmp/litematica-fabric-1.19.4-0.14.7.jar" \
        "$tmp/malilib-fabric-1.19.4-0.15.4.jar"
    while IFS= read -r name; do
        IFS=: read -r group artifact version classifier <<< "$name"
        jar=$hmcl/libraries/${group//.//}/$artifact/$version/$artifact-$version${classifier:+-$classifier}.jar
        [ -f "$jar" ] && printf '%s\n' "$jar"
    done < "$tmp/libs"
} > "$tmp/classpath"
classpath=$(paste -sd: "$tmp/classpath")

mkdir -p "$tmp/classes"
"$jdk/bin/javac" -proc:none -encoding UTF-8 --release 21 -cp "$classpath" -d "$tmp/classes" "$src" || die 'javac failed'
[ "$verify" -eq 1 ] || mkdir -p "$outdir"

cd "$tmp"
args=()
[ "$verify" -eq 1 ] && args+=(--verify)
args+=("$layout" "$outdir")
"$jdk/bin/java" -Djava.awt.headless=true -cp "$tmp/classes:$classpath" ExportUnicode "${args[@]}"
