#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0
"""Loads a server of its own with simulated players and says what it costs and how smooth it is.

    cargo build --release --locked -p romevi-server --bin romevi-server
    cargo build --release --locked -p romevi-link --example crowd
    python scripts/load/run.py --server <romevi-server> --crowd <crowd> --players 500 --group 16

A development server (this PC only, no license key) is started in a new folder under `--home`,
with one resource that places the players, and stopped again. The server gets the processors of
`--cores` and the players all the others, so neither takes the other's; the working time is read
per named thread. One line `RESULT {...}` at the end. Needs `psutil`. Never run by CI: the
figures are those of the machine and of whatever else runs on it, which is said with them.
"""

from __future__ import annotations

import argparse
import collections
import ctypes
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path

import psutil

PORT = 46951
MEGABYTE = 2**20
SETTINGS = """[server]
name = "load test"
development = true
max_players = 2048
verbosity = "info"
{threads}
[network]
listen = "127.0.0.1:{port}"
{voice}[resources]
start = ["place"]
"""
MANIFEST = "description 'Places the players of a load test'\n\nscripts { 'server.pluto' }\n"
# Groups stand as the crowd's own table has them (`examples/crowd/main.rs`). With cars, the first
# two of a group share one, the next two take turns driving a second, and one pedestrian walks.
PLACES = r"""
local CARS = %s
local FAR = %s
local SWAP_EVERY = 6000
local cars = {}

local function numbers(player)
    local group, member = player.Name:match('^g(%%d+)b(%%d+)$')
    return tonumber(group) ?? 0, tonumber(member) ?? 0
end

local function corner(group)
    return Vector3((group %% 16) * 700.0 - 5600.0, (group // 16) * 700.0 - 5600.0, 30.0)
end

local function car(group, which)
    local key = group * 2 + which
    if not cars[key] then
        local at = corner(group)
        cars[key] = Vehicle.Create(0x99, Vector3(at.x, at.y + 40.0 + which * 15.0, at.z))
    end
    return cars[key]
end

Player.OnJoining(function(player)
    local group, member = numbers(player)
    local at = corner(group)
    player:Spawn(Vector3(at.x + (member %% 12) * 3.0, at.y + (member // 12) * 3.0, at.z), 0.0)
end)

-- A pedestrian and a parked car that no player is near: one game keeps each.
if FAR then
    local placed = {}
    Player.OnSpawned(function(player)
        local group = numbers(player)
        if placed[group] then return end
        placed[group] = true
        local at = corner(group)
        Ped.Create(0x98, Vector3(at.x + 10.0, at.y - 110.0, at.z))
        Vehicle.Create(0x99, Vector3(at.x + 20.0, at.y - 110.0, at.z))
    end)
end

if CARS then
    local riders = {}
    Player.OnSpawned(function(player)
        local group, member = numbers(player)
        if member == 4 then
            local at = corner(group)
            Ped.Create(0x98, Vector3(at.x + 5.0, at.y - 10.0, at.z))
        end
        if member > 3 then return end
        local vehicle = car(group, member // 2)
        player:PutInVehicle(vehicle, member %% 2 == 0 ? -1 : 0)
        if member // 2 == 1 then
            riders[group] = riders[group] ?? {}
            riders[group][member %% 2] = player
        end
    end)
    Thread.Create(function()
        local turn = 0
        while true do
            Thread.Wait(SWAP_EVERY)
            turn = 1 - turn
            for group, pair in pairs(riders) do
                if pair[0] and pair[1] and pair[0]:IsConnected() and pair[1]:IsConnected() then
                    pair[1 - turn]:LeaveVehicle({ jump = true })
                    pair[turn]:PutInVehicle(car(group, 1), -1)
                    pair[1 - turn]:PutInVehicle(car(group, 1), 0)
                end
            end
        end
    end)
end
"""


def processors(text: str) -> list[int]:
    """`0-3` or `0,2,5` as processor numbers."""
    found: list[int] = []
    for part in text.split(","):
        low, _, high = part.partition("-")
        found.extend(range(int(low), int(high or low) + 1))
    return found


class ThreadNames:
    """The names of a process's threads (looked up once each)."""

    def __init__(self, process: psutil.Process) -> None:
        self.process = process
        self.known: dict[int, str] = {}
        if os.name == "nt":
            from ctypes import wintypes

            self.kernel = ctypes.windll.kernel32
            self.kernel.OpenThread.restype = wintypes.HANDLE
            self.kernel.GetThreadDescription.argtypes = [
                wintypes.HANDLE,
                ctypes.POINTER(ctypes.c_wchar_p),
            ]
            self.kernel.CloseHandle.argtypes = [wintypes.HANDLE]

    def look_up(self, thread: int) -> str:
        if os.name != "nt":
            try:
                name = Path(f"/proc/{self.process.pid}/task/{thread}/comm").read_text()
                return name.strip()
            except OSError:
                return "?"
        limited_query = 0x0800
        handle = self.kernel.OpenThread(limited_query, False, thread)
        if not handle:
            return "?"
        text = ctypes.c_wchar_p()
        answered = self.kernel.GetThreadDescription(handle, ctypes.byref(text)) >= 0
        self.kernel.CloseHandle(handle)
        return text.value if answered and text.value else "?"

    def worked(self) -> tuple[dict[int, float], dict[int, str]]:
        """The seconds each thread worked so far, and each one's name."""
        seconds: dict[int, float] = {}
        for thread in self.process.threads():
            if thread.id not in self.known:
                self.known[thread.id] = self.look_up(thread.id)
            seconds[thread.id] = thread.user_time + thread.system_time
        return seconds, self.known


def written(options: argparse.Namespace) -> Path:
    """The server's folder, made new."""
    home = Path(options.home) / f"{options.label}"
    shutil.rmtree(home, ignore_errors=True)
    place = home / "resources" / "place"
    place.mkdir(parents=True)
    threads = f"threads = {options.threads}" if options.threads else ""
    voice = f"[voice]\nradius = {options.voice}\n" if options.voice else ""
    settings = SETTINGS.format(port=PORT, voice=voice, threads=threads)
    (home / "server.toml").write_text(settings, encoding="utf-8")
    (place / "manifest.pluto").write_text(MANIFEST, encoding="utf-8")
    switches = tuple("true" if on else "false" for on in (options.cars, options.far))
    (place / "server.pluto").write_text(PLACES % switches, encoding="utf-8")
    return home


class Server:
    """The server under test, its log and its console."""

    def __init__(self, options: argparse.Namespace, home: Path) -> None:
        self.home = home
        self.lines: collections.deque[str] = collections.deque(maxlen=20_000)
        # Its processors are given before it starts, as a container's are: it counts them once. A
        # process has those of the one that starts it.
        own = psutil.Process()
        before = own.cpu_affinity()
        own.cpu_affinity(processors(options.cores))
        self.child = subprocess.Popen(
            [os.path.abspath(options.server), "serve"],
            cwd=home,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
        own.cpu_affinity(before)
        threading.Thread(target=self.read, daemon=True).start()
        time.sleep(3)
        if self.child.poll() is not None:
            raise SystemExit("the server ended:\n" + "\n".join(self.lines))
        self.process = psutil.Process(self.child.pid)
        self.names = ThreadNames(self.process)

    def read(self) -> None:
        for line in self.child.stdout:
            self.lines.append(line.rstrip())

    def status(self) -> list[str]:
        """What the console's `status` says now."""
        self.lines.append("---- status")
        self.child.stdin.write("status\n")
        self.child.stdin.flush()
        time.sleep(1.5)
        lines = list(self.lines)
        last = len(lines) - 1 - lines[::-1].index("---- status")
        return [line for line in lines[last + 1 :] if line.strip()]

    def cost(self) -> dict:
        """The working time so far, whole and by thread."""
        times = self.process.cpu_times()
        threads, names = self.names.worked()
        return {
            "at": time.perf_counter(),
            "user": times.user,
            "system": times.system,
            "threads": threads,
            "names": dict(names),
        }

    def stop(self) -> None:
        try:
            self.child.stdin.write("quit\n")
            self.child.stdin.flush()
            self.child.wait(20)
        except (OSError, subprocess.TimeoutExpired):
            print("the server had to be ended")
            self.child.kill()
        (self.home / "server.log").write_text("\n".join(self.lines), encoding="utf-8")


def between(before: dict, after: dict) -> dict:
    """What the server used from one `cost` to the next, in cores."""
    seconds = after["at"] - before["at"]
    by_name: collections.Counter[str] = collections.Counter()
    busiest = 0.0
    for thread, worked in after["threads"].items():
        share = (worked - before["threads"].get(thread, 0.0)) / seconds
        by_name[after["names"][thread]] += share
        busiest = max(busiest, share)
    whole = after["user"] + after["system"] - before["user"] - before["system"]
    system = after["system"] - before["system"]
    return {
        "cores": round(whole / seconds, 3),
        "system_share": round(system / whole, 2) if whole > 0 else 0.0,
        "busiest_thread": round(busiest, 3),
        "threads": {name: round(share, 3) for name, share in by_name.most_common(10)},
    }


def counted(server: Server, options: argparse.Namespace) -> dict:
    """The crowd's run, measured while it counts."""
    crowd = [os.path.abspath(options.crowd), "--server", f"127.0.0.1:{PORT}"]
    for name in ("players", "group", "seconds", "judged", "watchers", "talkers", "sharing"):
        crowd += [f"--{name}", str(getattr(options, name))]
    everyone = set(range(psutil.cpu_count()))
    others = sorted(everyone - set(processors(options.cores))) or sorted(everyone)
    errors = (server.home / "crowd.log").open("w", encoding="utf-8")
    child = subprocess.Popen(crowd, stdout=subprocess.PIPE, stderr=errors, text=True)
    process = psutil.Process(child.pid)
    process.cpu_affinity(others)
    result: dict = {}
    before: dict = {}
    crowd_before = 0.0
    try:
        for line in child.stdout:
            if line.startswith("COUNTING"):
                psutil.cpu_percent(None, percpu=True)
                before, crowd_before = server.cost(), sum(process.cpu_times()[:2])
            elif line.startswith("COUNTED"):
                after, crowd_after = server.cost(), sum(process.cpu_times()[:2])
                result.update(between(before, after))
                seconds = after["at"] - before["at"]
                result["crowd_cores"] = round((crowd_after - crowd_before) / seconds, 3)
                result["pc_percent"] = psutil.cpu_percent(None, percpu=True)
                result["megabytes"] = server.process.memory_info().rss // MEGABYTE
                result["thread_count"] = server.process.num_threads()
                result["status"] = server.status()
            elif line.startswith("CROWD "):
                result["crowd"] = json.loads(line.removeprefix("CROWD "))
    finally:
        child.kill()
        errors.close()
    return result


def idle(server: Server, seconds: float) -> dict:
    """What the server costs with nothing to do."""
    before = server.cost()
    time.sleep(seconds)
    used = between(before, server.cost())
    return {
        "cores": used["cores"],
        "threads": server.process.num_threads(),
        "megabytes": server.process.memory_info().rss // MEGABYTE,
    }


def games_running() -> bool:
    names = {(p.info["name"] or "").lower() for p in psutil.process_iter(["name"])}
    return bool(names & {"gta6.exe", "vodka.exe"})


def read_options() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--server", required=True, help="the romevi-server program")
    parser.add_argument("--crowd", required=True, help="the crowd example of romevi-link")
    parser.add_argument("--home", required=True, help="where the server's folder is made")
    parser.add_argument("--label", default="run")
    parser.add_argument("--players", type=int, default=16)
    parser.add_argument("--group", type=int, default=16, help="players that see each other")
    parser.add_argument("--seconds", type=int, default=20)
    parser.add_argument("--cores", default="0-2", help="the server's processors, 0-2 or 0,2")
    parser.add_argument("--threads", type=int, default=0, help="server.threads (0: not set)")
    parser.add_argument("--judged", type=int, default=4, help="groups whose movement is judged")
    parser.add_argument("--watchers", type=int, default=4, help="watchers in each of them")
    parser.add_argument("--talkers", type=int, default=0, help="speakers in each group")
    parser.add_argument("--sharing", type=int, default=32, help="games on one socket")
    parser.add_argument("--voice", type=int, default=0, help="the voice radius (0: off)")
    parser.add_argument("--cars", action="store_true", help="cars and a pedestrian per group")
    parser.add_argument("--far", action="store_true", help="things 100 m from every player")
    return parser.parse_args()


def main() -> None:
    sys.stdout.reconfigure(encoding="utf-8")
    options = read_options()
    if games_running():
        raise SystemExit("a game runs on this PC: not now")
    server = Server(options, written(options))
    result = {name: value for name, value in vars(options).items() if name not in ("home",)}
    try:
        result["idle"] = idle(server, 5)
        if options.players:
            result.update(counted(server, options))
            time.sleep(5)
            result["after"] = idle(server, 5)
    finally:
        server.stop()
    wrong = re.compile("WARN|ERROR|warning|error|panicked")
    result["complaints"] = [line[:200] for line in server.lines if wrong.search(line)][:6]
    # An entity that went back and forth between two games: the server says so once a minute.
    result["handed_to_and_fro"] = sum("changed hands" in line for line in server.lines)
    print("RESULT " + json.dumps(result, ensure_ascii=False))


if __name__ == "__main__":
    main()
