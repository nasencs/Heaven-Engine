#!/usr/bin/env bash
# Runs the game once and samples its memory (Linux /proc) into a TSV file.
#
# Usage:
#   scripts/mem-sample.sh [-b BINARY] [-o OUT_DIR] [-i INTERVAL_S] [-s STEADY_FROM_S] [-t STOP_AFTER_S]
#                         LABEL [-- GAME_ARGS...]
#
# -t stops the game (SIGTERM) after STOP_AFTER_S seconds, for runs that do not exit by themselves
# (title screen, menus).
# Example (exits by itself after the capture at 30 s):
#   scripts/mem-sample.sh -s 10 bopeebo -- --song:bopeebo --botplay \
#       --capture-ms:30000 --capture-out:/tmp/heaven-captures
#
# Output: OUT_DIR/LABEL.tsv (t, rss, anon, file, shmem, dev, nvidiactl, llvm in MiB; dev = resident
# /dev/* mappings i.e. GPU driver memory, llvm = libLLVM + libvulkan_lvp) and OUT_DIR/LABEL.log
# (game output). Prints the peak and the steady-state averages (samples with t >= STEADY_FROM_S,
# default: the second half of the run).
# Set HEAVEN_MEM_REPORT=1 in the environment to also get the in-game [MemReport] lines in the log.
set -euo pipefail
export LC_NUMERIC=C

binary="./target/debug/heaven"
out_dir="target/mem"
interval="0.25"
steady_from=""
stop_after=""
stopped=0

usage() {
    awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "$0"
    exit "${1:-2}"
}

while getopts "b:o:i:s:t:h" opt; do
    case "$opt" in
        b) binary="$OPTARG" ;;
        o) out_dir="$OPTARG" ;;
        i) interval="$OPTARG" ;;
        s) steady_from="$OPTARG" ;;
        t) stop_after="$OPTARG" ;;
        h) usage 0 ;;
        *) usage ;;
    esac
done
shift $((OPTIND - 1))
[ $# -ge 1 ] || usage
label="$1"
shift
if [ "${1:-}" = "--" ]; then
    shift
fi

if [ "$(uname -s)" != "Linux" ]; then
    echo "mem-sample.sh needs Linux /proc" >&2
    exit 2
fi
if [ ! -x "$binary" ]; then
    echo "binary not found or not executable: $binary" >&2
    exit 2
fi

mkdir -p "$out_dir"
tsv="$out_dir/$label.tsv"
log="$out_dir/$label.log"

"$binary" "$@" >"$log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' INT TERM

start_ns=$(date +%s%N)
printf 't\trss\tanon\tfile\tshmem\tdev\tnvidiactl\tllvm\n' >"$tsv"
while kill -0 "$pid" 2>/dev/null; do
    now_ns=$(date +%s%N)
    t=$(awk -v a="$start_ns" -v b="$now_ns" 'BEGIN { printf "%.2f", (b - a) / 1e9 }')
    if [ -n "$stop_after" ] && awk -v t="$t" -v s="$stop_after" 'BEGIN { exit !(t + 0 >= s + 0) }'; then
        kill "$pid" 2>/dev/null || true
        stopped=1
        break
    fi
    status=$(cat "/proc/$pid/status" 2>/dev/null || true)
    smaps_vals=$(awk '
        /^[0-9a-f]+-[0-9a-f]+ / {
            dev = ($6 ~ /^\/dev\//)
            nv = ($6 ~ /^\/dev\/nvidiactl/)
            ll = ($6 ~ /libLLVM|libvulkan_lvp/)
        }
        /^Rss:/ {
            if (dev) d += $2
            if (nv) n += $2
            if (ll) l += $2
        }
        END { printf "%d %d %d\n", d + 0, n + 0, l + 0 }' "/proc/$pid/smaps" 2>/dev/null || echo "0 0 0")
    read -r dev_kb nvidia_kb llvm_kb <<<"${smaps_vals:-0 0 0}"
    if [ -n "$status" ]; then
        printf '%s\n' "$status" | awk -v t="$t" -v dev="$dev_kb" -v nv="$nvidia_kb" -v ll="$llvm_kb" '
            /^VmRSS:/ { r = $2 } /^RssAnon:/ { a = $2 } /^RssFile:/ { f = $2 } /^RssShmem:/ { s = $2 }
            END { if (r) printf "%s\t%.1f\t%.1f\t%.1f\t%.1f\t%.1f\t%.1f\t%.1f\n", t, r/1024, a/1024, f/1024, s/1024, dev/1024, nv/1024, ll/1024 }' >>"$tsv"
    fi
    sleep "$interval"
done
set +e
wait "$pid"
code=$?
set -e
if [ "$stopped" = 1 ]; then
    echo "stopped after ${stop_after}s (game exit status $code)"
    code=0
fi

echo "exit=$code samples=$(($(wc -l <"$tsv") - 1)) tsv=$tsv log=$log"
awk -F'\t' -v steady="$steady_from" '
    NR == 1 { next }
    { n++; t[n] = $1; for (c = 2; c <= 8; c++) v[n, c] = $c
      if ($2 > peak) { peak = $2; peak_t = $1; peak_anon = $3 }
      if ($3 > peak_anon_max) peak_anon_max = $3 }
    END {
        if (n == 0) { print "no samples"; exit 1 }
        from = (steady == "") ? t[int(n / 2) + 1] : steady
        for (i = 1; i <= n; i++) if (t[i] + 0 >= from + 0) {
            m++; for (c = 2; c <= 8; c++) sum[c] += v[i, c]
        }
        printf "peak:   rss %.1f MiB at %ss (anon %.1f) | max anon %.1f MiB\n", peak, peak_t, peak_anon, peak_anon_max
        if (m == 0) { printf "steady: no samples after %ss\n", from; exit 0 }
        printf "steady (t >= %ss, %d samples): rss %.1f anon %.1f file %.1f shmem %.1f dev %.1f nvidiactl %.1f llvm %.1f MiB\n",
            from, m, sum[2]/m, sum[3]/m, sum[4]/m, sum[5]/m, sum[6]/m, sum[7]/m, sum[8]/m
    }' "$tsv"
exit "$code"
