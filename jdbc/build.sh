#!/bin/sh
# Compiles the JDBC bridge into the JAR that Sonda carries inside it. The JAR
# is kept in the repository, so building Sonda doesn't need Java; run this
# after changing the sources. Needs JDK 17 (CI checks the JAR with it).
set -e
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
javac -Xlint:all -Werror --release 11 -d "$out" $(find src -name '*.java' | LC_ALL=C sort)
target=../crates/core/src/infrastructure/db/jdbc/bridge.jar
mkdir -p "$(dirname "$target")"
rm -f "$target"
jar --create --file "$target" --date=2026-01-01T00:00:00Z --main-class io.github.ferrugemdeminas.sonda.Bridge -C "$out" .
ls -l "$target"
