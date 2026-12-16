#!/usr/bin/env python3
"""Drive song -> song (or menu -> song -> menu) cycles through the editor bridge and print
memory after each step.

Usage (run with `python3 -I`):
    python3 -I scripts/mem-cycle.py --cycles 20
    python3 -I scripts/mem-cycle.py --cycles 10 --via-menu --songs bopeebo
    python3 -I scripts/mem-cycle.py --binary target/release/heaven --songs stress,bopeebo

The game is started with `--song:<first song> --botplay --editor-bridge:<port>`. Song -> song
mode sends `load_song` requests (the editor reload path). `--via-menu` instead sends
`exit_to_menu`, waits for the main menu, records memory there, then `menu_launch` (the same
launch path as confirming a freeplay entry).

After each step the script waits until the scene is ready plus `--settle` seconds, then
records /proc/<pid>/status and the game's `mem_report` counters (entities, images, CPU-side
image bytes, audio sources, atlas layouts). `--trim` additionally sends `trim_heap` before
recording. A TSV is written with `--tsv`. At the end a per-label summary prints the first and
last values and the least-squares slope per cycle.

Linux only (reads /proc). Needs a build with editor-bridge protocol >= 1.1.0.
"""

import argparse
import json
import os
import socket
import subprocess
import sys
import time

MIB = 1024 * 1024


def parse_args():
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    p.add_argument("--binary", default="./target/debug/heaven")
    p.add_argument("--port", type=int, default=19747)
    p.add_argument("--cycles", type=int, default=20)
    p.add_argument("--songs", default="stress,darnell,bopeebo",
                   help="comma-separated song ids visited every cycle")
    p.add_argument("--start-song", default="bopeebo")
    p.add_argument("--difficulty", default=None)
    p.add_argument("--settle", type=float, default=3.0,
                   help="seconds to wait after a step is ready before recording")
    p.add_argument("--timeout", type=float, default=60.0,
                   help="seconds to wait for a step to become ready")
    p.add_argument("--via-menu", action="store_true",
                   help="cycle menu -> song -> menu instead of song -> song")
    p.add_argument("--include-title", action="store_true",
                   help="with --via-menu, also visit Title -> MainMenu -> Freeplay each cycle")
    p.add_argument("--trim", action="store_true",
                   help="send trim_heap (glibc malloc_trim) before every recording")
    p.add_argument("--tsv", default=None, help="write all rows to this TSV file")
    p.add_argument("--log", default="target/mem/mem-cycle.log", help="game output log")
    p.add_argument("--extra-arg", action="append", default=[],
                   help="extra game argument (repeatable)")
    return p.parse_args()


class Bridge:
    def __init__(self, port, timeout):
        self.sock = None
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            try:
                self.sock = socket.create_connection(("127.0.0.1", port), timeout=5)
                break
            except OSError:
                time.sleep(0.5)
        if self.sock is None:
            raise RuntimeError(f"could not connect to the editor bridge on port {port}")
        self.sock.settimeout(timeout)
        self.reader = self.sock.makefile("r", encoding="utf-8")
        self.next_id = 0

    def request(self, method, params=None):
        self.next_id += 1
        rid = self.next_id
        msg = {"id": rid, "method": method}
        if params is not None:
            msg["params"] = params
        self.sock.sendall((json.dumps(msg) + "\n").encode("utf-8"))
        while True:
            line = self.reader.readline()
            if not line:
                raise RuntimeError("editor bridge closed the connection")
            try:
                data = json.loads(line)
            except json.JSONDecodeError:
                continue
            if data.get("id") == rid:
                return data
            # Telemetry events and unrelated responses are skipped.

    def ok(self, method, params=None):
        resp = self.request(method, params)
        if not resp.get("ok"):
            raise RuntimeError(f"{method} failed: {resp.get('error')}")
        return resp.get("result") or {}


def proc_status(pid):
    out = {}
    with open(f"/proc/{pid}/status", encoding="utf-8") as f:
        for line in f:
            key, _, rest = line.partition(":")
            if key in ("VmRSS", "RssAnon", "RssFile", "RssShmem"):
                out[key] = int(rest.split()[0]) * 1024
    return out


def proc_smaps_breakdown(pid):
    """Returns (dev_bytes, nvidiactl_bytes, llvm_bytes) from /proc/<pid>/smaps."""
    dev = 0
    nvidiactl = 0
    llvm = 0
    in_dev = False
    in_nv = False
    in_llvm = False
    with open(f"/proc/{pid}/smaps", encoding="utf-8") as f:
        for line in f:
            if line.startswith("Rss:"):
                if in_dev or in_nv or in_llvm:
                    kb = int(line.split()[1]) * 1024
                    if in_dev:
                        dev += kb
                    if in_nv:
                        nvidiactl += kb
                    if in_llvm:
                        llvm += kb
            else:
                parts = line.split()
                if parts and "-" in parts[0] and all(c in "0123456789abcdefABCDEF-" for c in parts[0]):
                    path = parts[5] if len(parts) > 5 else ""
                    in_dev = path.startswith("/dev/")
                    in_nv = path.startswith("/dev/nvidiactl")
                    in_llvm = ("libLLVM" in path) or ("libvulkan_lvp" in path)
    return dev, nvidiactl, llvm


def wait_until(bridge, predicate, timeout, what):
    deadline = time.monotonic() + timeout
    state = {}
    while time.monotonic() < deadline:
        resp = bridge.request("get_state")
        if resp.get("ok"):
            state = resp.get("result") or {}
            if predicate(state):
                return state
        time.sleep(0.25)
    raise RuntimeError(f"timed out waiting for {what}; last state: {state}")


def song_ready(song_id):
    def pred(state):
        return (state.get("scene") == "Play"
                and state.get("songId") == song_id
                and state.get("phase") not in (None, "Loading"))
    return pred


def menu_ready(state):
    return (state.get("scene") == "MainMenu" and state.get("menuActive")
            and not state.get("transitioning"))


def title_ready(state):
    return state.get("scene") == "Title" and not state.get("transitioning")


COLUMNS = ["step", "cycle", "label", "rss", "anon", "file", "shmem", "dev", "nvidiactl", "llvm",
           "entities", "images", "cpuImages", "cpuImageMiB", "audio", "audioMiB",
           "songMix", "songMixMiB", "sfx", "sfxMiB", "layouts"]


def record(bridge, pid, args, step, cycle, label):
    if args.trim:
        bridge.ok("trim_heap")
        time.sleep(0.2)
    mem = bridge.ok("mem_report")
    st = proc_status(pid)
    dev_b, nv_b, llvm_b = proc_smaps_breakdown(pid)
    row = {
        "step": step, "cycle": cycle, "label": label,
        "rss": st.get("VmRSS", 0) / MIB,
        "anon": st.get("RssAnon", 0) / MIB,
        "file": st.get("RssFile", 0) / MIB,
        "shmem": st.get("RssShmem", 0) / MIB,
        "dev": (mem.get("deviceMappedBytes") or dev_b) / MIB,
        "nvidiactl": nv_b / MIB,
        "llvm": llvm_b / MIB,
        "entities": mem.get("entities", 0),
        "images": mem.get("images", 0),
        "cpuImages": mem.get("cpuImages", 0),
        "cpuImageMiB": mem.get("cpuImageBytes", 0) / MIB,
        "audio": mem.get("audioSources", 0),
        "audioMiB": mem.get("audioSourceBytes", 0) / MIB,
        "songMix": mem.get("syncedSongs", 0),
        "songMixMiB": mem.get("syncedSongPcmBytes", 0) / MIB,
        "sfx": mem.get("pcmSfx", 0),
        "sfxMiB": mem.get("pcmSfxBytes", 0) / MIB,
        "layouts": mem.get("atlasLayouts", 0),
    }
    print(f"{step:4d} c{cycle:<3d} {label:12s} rss {row['rss']:7.1f} anon {row['anon']:7.1f} "
          f"file {row['file']:6.1f} shmem {row['shmem']:5.1f} dev {row['dev']:6.1f} "
          f"nv {row['nvidiactl']:5.1f} llvm {row['llvm']:4.1f} MiB | ent {row['entities']:5d} "
          f"img {row['images']:3d} cpu {row['cpuImages']:3d}/{row['cpuImageMiB']:6.1f} MiB "
          f"aud {row['audio']:3d} mix {row['songMix']}/{row['songMixMiB']:4.2f} "
          f"sfx {row['sfx']:2d}/{row['sfxMiB']:4.2f} lay {row['layouts']:3d}",
          flush=True)
    return row


def slope(xs, ys):
    n = len(xs)
    if n < 2:
        return 0.0
    mx = sum(xs) / n
    my = sum(ys) / n
    den = sum((x - mx) ** 2 for x in xs)
    return 0.0 if den == 0 else sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / den


def summarize(rows):
    print("\nsummary (first -> last, slope per cycle):")
    labels = []
    for r in rows:
        if r["label"] not in labels:
            labels.append(r["label"])
    for label in labels:
        sel = [r for r in rows if r["label"] == label]
        if len(sel) < 2:
            continue
        xs = [r["cycle"] for r in sel]
        parts = []
        for key in ("rss", "anon", "dev", "nvidiactl", "llvm", "entities", "images",
                    "cpuImageMiB", "songMixMiB", "layouts"):
            first, last = sel[0][key], sel[-1][key]
            fmt = "{:.1f}" if isinstance(first, float) else "{}"
            parts.append(f"{key} {fmt.format(first)}->{fmt.format(last)} "
                         f"({slope(xs, [r[key] for r in sel]):+.2f}/c)")
        print(f"  {label:12s} n={len(sel)}: " + ", ".join(parts))


def main():
    args = parse_args()
    if not sys.platform.startswith("linux"):
        print("mem-cycle.py needs Linux /proc", file=sys.stderr)
        return 2
    songs = [s.strip() for s in args.songs.split(",") if s.strip()]
    if not songs:
        print("--songs is empty", file=sys.stderr)
        return 2
    os.makedirs(os.path.dirname(os.path.abspath(args.log)), exist_ok=True)
    cmd = [args.binary, f"--song:{args.start_song}", "--botplay",
           f"--editor-bridge:{args.port}"] + args.extra_arg
    if args.difficulty:
        cmd.append(f"--difficulty:{args.difficulty}")
    log = open(args.log, "w", encoding="utf-8")
    game = subprocess.Popen(cmd, stdout=log, stderr=subprocess.STDOUT)
    rows = []
    try:
        bridge = Bridge(args.port, args.timeout)
        wait_until(bridge, song_ready(args.start_song), args.timeout, args.start_song)
        time.sleep(args.settle)
        step = 0
        current_song = args.start_song
        rows.append(record(bridge, game.pid, args, step, 0, f"start:{args.start_song}"))
        for cycle in range(1, args.cycles + 1):
            for song in songs:
                if args.via_menu:
                    if args.include_title:
                        bridge.ok("exit_to_menu", {"screen": "root"})
                        wait_until(bridge, menu_ready, args.timeout, "main menu")
                        bridge.ok("open_menu", {"screen": "title"})
                        wait_until(bridge, title_ready, args.timeout, "title")
                        time.sleep(args.settle)
                        step += 1
                        rows.append(record(bridge, game.pid, args, step, cycle, "title"))
                        bridge.ok("open_menu", {"screen": "freeplay"})
                        wait_until(bridge, menu_ready, args.timeout, "main menu")
                    else:
                        bridge.ok("exit_to_menu", {"screen": "freeplay"})
                        wait_until(bridge, menu_ready, args.timeout, "main menu")
                    time.sleep(args.settle)
                    step += 1
                    rows.append(record(bridge, game.pid, args, step, cycle, "menu"))
                    params = {"song_id": song}
                    if args.difficulty:
                        params["difficulty"] = args.difficulty
                    bridge.ok("menu_launch", params)
                else:
                    prev_state = bridge.request("get_state").get("result") or {}
                    prev_time_ms = prev_state.get("timeMs")
                    params = {"song_id": song, "paused": False}
                    if args.difficulty:
                        params["difficulty"] = args.difficulty
                    bridge.ok("load_song", params)
                    # The reload is applied on a later frame; wait for it to start before
                    # polling song_ready (important when reloading the same song id).
                    if song == current_song:
                        deadline = time.monotonic() + 2.0
                        while time.monotonic() < deadline:
                            st = bridge.request("get_state").get("result") or {}
                            if st.get("phase") == "Loading" or (
                                isinstance(prev_time_ms, (int, float))
                                and isinstance(st.get("timeMs"), (int, float))
                                and st["timeMs"] < prev_time_ms
                            ):
                                break
                            time.sleep(0.05)
                    else:
                        time.sleep(0.5)
                wait_until(bridge, song_ready(song), args.timeout, song)
                current_song = song
                time.sleep(args.settle)
                step += 1
                rows.append(record(bridge, game.pid, args, step, cycle, song))
    except (RuntimeError, OSError) as err:
        print(f"error: {err}", file=sys.stderr)
        return 1
    finally:
        game.terminate()
        try:
            game.wait(timeout=10)
        except subprocess.TimeoutExpired:
            game.kill()
        log.close()
        if args.tsv and rows:
            os.makedirs(os.path.dirname(os.path.abspath(args.tsv)), exist_ok=True)
            with open(args.tsv, "w", encoding="utf-8") as f:
                f.write("\t".join(COLUMNS) + "\n")
                for r in rows:
                    f.write("\t".join(
                        f"{r[c]:.2f}" if c in ("songMixMiB", "sfxMiB")
                        else (f"{r[c]:.1f}" if isinstance(r[c], float) else str(r[c]))
                        for c in COLUMNS
                    ) + "\n")
        if rows:
            summarize(rows)
    return 0


if __name__ == "__main__":
    sys.exit(main())
