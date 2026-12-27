#!/usr/bin/env python3
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Starts a finished server package, or the container image, once before it is published.

    python scripts/try-server.py <package.zip>
    python scripts/try-server.py --image <image>

As an owner would: unpack it, `init`, `check`, start it with the example resources. It runs as a
development server (this PC only, no license key, not on the portal); two bots join, are spawned and
leave, and it is stopped cleanly. Fails
with the server's log when any of it does not go as it should, or takes longer than TIME_LIMIT.
Standard library only.
"""

import os
import re
import socket
import subprocess
import sys
import tempfile
import threading
import time
import uuid
import zipfile
from pathlib import Path

TIME_LIMIT = 180
BOTS = 2
# How long the bots stay, in seconds.
STAY = 10
# How long one command that starts nothing may take.
COMMAND = 60
# The server's folder in the image, and its port there (deploy/server.Dockerfile).
IMAGE_FOLDER = "/romevi"
IMAGE_PORT = 46060
READY = " ready "
RESOURCES = "[examples]"
# Lines the log must not have: an error of the server, a resource or a script, and a panic.
WRONG = re.compile(r"(?m)^\d\d:\d\d:\d\d +\w+ +error: .*$|^.*panicked at.*$")
STARTED = re.compile(r"(?m)^\S+ +resource +\S+ started\b")


class Failed(Exception):
    pass


def for_testing(text, port):
    """The starter server.toml as a development server's on `port`."""
    text, on = re.subn(r"(?m)^# ?development = false$", "development = true", text)
    text, at = re.subn(r'(?m)^listen = "[^"]*"$', f'listen = "127.0.0.1:{port}"', text, count=1)
    text, first = re.subn(r"(?m)^start = \[$", f'start = [\n    "{RESOURCES}",', text, count=1)
    if (on, at, first) != (1, 1, 1):
        raise Failed("the starter server.toml has no `# development = false`, `listen` or `start` to change")
    return text


def free_port():
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as found:
        found.bind(("127.0.0.1", 0))
        return found.getsockname()[1]


class Package:
    """The unpacked zip: its program, run in its own folder."""

    def __init__(self, package, folder):
        with zipfile.ZipFile(package) as archive:
            archive.extractall(folder)
        self.folder = Path(folder)
        self.port = free_port()
        name = "romevi-server.exe" if os.name == "nt" else "romevi-server"
        self.program = self.folder / name
        if not self.program.is_file():
            raise Failed(f"the package has no {name}")
        for program in (self.program, self.folder / name.replace("server", "relay")):
            program.chmod(0o755)
        self.start = [str(self.program)]

    def command(self, *arguments):
        return [str(self.program), *arguments]

    def stop(self, server):
        server.stdin.write("quit\n")
        server.stdin.flush()

    def clean_up(self):
        pass


class Image:
    """The container image: the server's folder is mounted, the bots run beside the server."""

    def __init__(self, image, folder):
        self.folder, self.image, self.port = Path(folder), image, IMAGE_PORT
        # The image's user is not this one.
        self.folder.chmod(0o777)
        self.name = f"try-server-{uuid.uuid4().hex[:8]}"

    @property
    def start(self):
        # Asked for after `init` made the files the server's folder is mounted with.
        return ["docker", "run", "--rm", "--name", self.name, "--network", "none", *self.mounts(), self.image]

    def mounts(self):
        files = [name for name in ("server.toml", "permissions.toml", "secrets.toml") if (self.folder / name).is_file()]
        return [part for name in files for part in ("-v", f"{self.folder / name}:{IMAGE_FOLDER}/{name}:ro")]

    def command(self, *arguments):
        if arguments[0] == "init":
            return ["docker", "run", "--rm", "-v", f"{self.folder}:/made", self.image, "init", "--directory", "/made"]
        if arguments[0] == "bot":
            return ["docker", "run", "--rm", "--network", f"container:{self.name}", self.image, *arguments]
        return ["docker", "run", "--rm", *self.mounts(), self.image, *arguments, "--config", f"{IMAGE_FOLDER}/server.toml"]

    def stop(self, _server):
        subprocess.run(["docker", "stop", "--time", "30", self.name], check=True, capture_output=True, timeout=COMMAND)

    def clean_up(self):
        subprocess.run(["docker", "rm", "--force", self.name], capture_output=True, timeout=COMMAND)


class Server:
    """The running server, with every line it writes."""

    def __init__(self, tried):
        self.lines = []
        self.process = subprocess.Popen(
            tried.start, cwd=tried.folder, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            text=True, encoding="utf-8", errors="replace",
        )
        self.reader = threading.Thread(target=self.read, daemon=True)
        self.reader.start()

    def read(self):
        for line in self.process.stdout:
            self.lines.append(line.rstrip())

    def log(self):
        return "\n".join(self.lines)

    def wait_for(self, words, until):
        while words not in self.log():
            if self.process.poll() is not None:
                raise Failed(f"the server ended by itself with exit code {self.process.returncode}")
            if time.monotonic() > until:
                raise Failed(f"the server did not say {words!r} in time")
            time.sleep(0.2)


def run(tried, what, *arguments, seconds=COMMAND):
    try:
        done = subprocess.run(tried.command(*arguments), cwd=tried.folder, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=seconds)
    except subprocess.TimeoutExpired as late:
        raise Failed(f"{what} took longer than {seconds} s") from late
    said = (done.stdout + done.stderr).strip()
    if done.returncode != 0:
        raise Failed(f"{what} ended with exit code {done.returncode}:\n{said}")
    print(f"ok: {what}")
    return said


def go(tried):
    until = time.monotonic() + TIME_LIMIT
    run(tried, "init", "init", "--directory", ".")
    settings = tried.folder / "server.toml"
    changed = for_testing(settings.read_text(encoding="utf-8"), tried.port)
    # The image's user made the file: it is replaced, not written to.
    settings.unlink()
    settings.write_text(changed, encoding="utf-8", newline="\n")
    run(tried, "check", "check")
    server = Server(tried)
    try:
        server.wait_for(READY, until)
        print("ok: started")
        said = run(tried, "bots", "bot", "--server", f"127.0.0.1:{tried.port}", "--count", str(BOTS), "--walk", "--seconds", str(STAY), seconds=STAY + COMMAND)
        for word in ("joined", "spawned"):
            if (count := len(re.findall(rf"(?m)^.*\b{word}\b", said))) < BOTS:
                raise Failed(f"{count} of {BOTS} bots {word}:\n{said}")
        if server.process.poll() is not None:
            raise Failed(f"the server ended with exit code {server.process.returncode} while bots were on it")
        tried.stop(server.process)
        try:
            code = server.process.wait(timeout=max(1, until - time.monotonic()))
        except subprocess.TimeoutExpired as late:
            raise Failed("the server did not stop in time") from late
        server.reader.join(timeout=5)
        if code != 0:
            raise Failed(f"the server stopped with exit code {code}")
        if wrong := WRONG.findall(server.log()):
            raise Failed(f"{len(wrong)} errors, the first: {wrong[0]}")
        if not STARTED.search(server.log()):
            raise Failed("no example resource started")
        print("ok: stopped")
    except Failed as failure:
        raise Failed(f"{failure}\n--- the server's log ---\n{server.log()}") from failure
    finally:
        if server.process.poll() is None:
            server.process.kill()
        tried.clean_up()


def main(arguments):
    image = arguments[:1] == ["--image"]
    if len(arguments) != (2 if image else 1):
        sys.exit(__doc__)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        try:
            go(Image(arguments[1], folder) if image else Package(arguments[0], folder))
        except Failed as failure:
            sys.exit(f"try-server: {failure}")


if __name__ == "__main__":
    main(sys.argv[1:])
