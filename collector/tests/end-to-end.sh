#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Has the code of the player's app send its report to a collector, both on
# this computer, and looks at the totals that come of it.
#
#   collector/tests/end-to-end.sh
#
# PHP names the program to run (default php), and PORT the port the collector
# listens on, on this computer only (default 8127).
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
php=${PHP:-php}
port=${PORT:-8127}
home=$(mktemp -d)
server=
finish() {
    [ -z "$server" ] || kill "$server" 2>/dev/null || true
    rm -rf "$home"
}
trap finish EXIT
trap 'exit 1' INT TERM

for part in public src apps bin settings.sample.php; do cp -r "$here/$part" "$home/"; done
echo "a password for a test" | "$php" "$home/bin/set-up.php"
"$php" -S "127.0.0.1:$port" -t "$home/public" "$home/public/index.php" 2>"$home/server.log" &
server=$!
tries=0
until curl -s -o /dev/null "http://127.0.0.1:$port/"; do
    tries=$((tries + 1))
    [ "$tries" -lt 50 ] || { cat "$home/server.log" >&2; exit 1; }
    sleep 0.1
done

(cd "$here/.." && SONORA_POCKET_COLLECTOR_AT="http://127.0.0.1:$port/v1/report" cargo test -q --release -p sonora-runtime a_running_collector -- --ignored)

version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/../Cargo.toml" | head -1)
"$php" -r '
    [, $file, $version] = $argv;
    $totals = [];
    $rows = (new SQLite3($file))->query("SELECT week, field, value, count FROM totals");
    while ($row = $rows->fetchArray(SQLITE3_NUM)) {
        echo implode("  ", $row), "\n";
        $totals["$row[1] $row[2]"] = $row[3];
    }
    $right = ($totals["reports "] ?? 0) === 2 && ($totals["version $version"] ?? 0) === 2;
    echo $right ? "Both reports were counted.\n" : "Two reports of version $version were to be counted.\n";
    exit($right ? 0 : 1);
' "$home/data/totals.sqlite" "$version"
