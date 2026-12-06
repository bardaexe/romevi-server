# /// script
# requires-python = ">=3.12"
# dependencies = []
# ///
# How to run: python3 webhook.py (private configuration comes from environment).
"""Dependency-free, notifications-only Discord audit worker; never issues moderation."""
from __future__ import annotations

import http.client
import json
import math
import os
import re
import signal
import socket
import ssl
import sys
import threading
import time
from collections.abc import Callable, Mapping
from contextlib import closing
from dataclasses import dataclass, field
from pathlib import Path
from types import FrameType
from typing import Final, TypeAlias

Json: TypeAlias = None | bool | int | float | str | list["Json"] | dict[str, "Json"]
MAX_REPLY: Final = 262144
WEBHOOK: Final = re.compile(r"https://discord\.com/api/webhooks/[0-9]{1,20}/[A-Za-z0-9._-]{20,256}")


class AdapterError(Exception):
    """Fixed, nonsecret operational error safe for logs."""


def webhook_path(url: str) -> str:
    if not WEBHOOK.fullmatch(url):
        raise AdapterError("Invalid private webhook configuration")
    return url.removeprefix("https://discord.com") + "?wait=true"


@dataclass(frozen=True, slots=True)
class Config:
    port: int
    token: str = field(repr=False)
    webhook: str = field(repr=False)

    @classmethod
    def load(cls, env: Mapping[str, str]) -> Config:
        """Read only a bounded private file; never interpolate its contents into errors."""
        try:
            path = Path(env["LEONIDA_DISCORD_PRIVATE_CONFIG"])
            with path.open("rb") as source:
                raw = source.read(16385)
            if len(raw) > 16384:
                raise AdapterError("Private configuration exceeds size limit")
            data: Json = json.loads(raw)
            match data:
                case {"webhookUrl": str() as url}:
                    webhook_path(url)
                case _:
                    raise AdapterError("Invalid private webhook configuration")
            port = int(env["DARNER_ADMIN_PORT"])
            token = env["DARNER_ADMIN_TOKEN"]
            if not 1 <= port <= 65535 or not 32 <= len(token.encode("utf-8")) <= 256:
                raise AdapterError("Invalid private bridge configuration")
            return cls(port, token, url)
        except (OSError, KeyError, ValueError, UnicodeError, RecursionError):
            raise AdapterError("Private configuration unavailable or invalid") from None


@dataclass(frozen=True, slots=True)
class Cursor:
    sequence: str = "0"
    instance: str | None = None


@dataclass(frozen=True, slots=True)
class Event:
    sequence: str
    category: str
    player: str
    detail: str

    def line(self) -> str:
        return f"[{self.sequence}] {self.category} player={self.player} {self.detail}\n"


@dataclass(frozen=True, slots=True)
class Batch:
    cursor: Cursor
    gap: bool
    events: tuple[Event, ...]


def decimal(value: Json) -> str:
    match value:
        case str() as text if re.fullmatch(r"[0-9]{1,20}", text) and int(text) <= 18446744073709551615:
            return text
        case _:
            raise AdapterError("Invalid bridge sequence or player ID")


def parse_batch(raw: bytes) -> Batch:
    try:
        data: Json = json.loads(raw)
        match data:
            case {"ok": True, "result": {"instance": str() as instance, "cursor": cursor, "gap": bool() as gap, "events": list() as rows}}:
                if not 1 <= len(instance) <= 128 or len(rows) > 128:
                    raise AdapterError("Invalid bridge batch")
                events: list[Event] = []
                previous = -1
                for row in rows:
                    match row:
                        case {"sequence": seq, "category": str() as category, "player": player, "detail": str() as detail}:
                            sequence = decimal(seq)
                            if int(sequence) <= previous or len(category) > 64 or len(detail) > 256:
                                raise AdapterError("Invalid bridge event")
                            previous = int(sequence)
                            events.append(Event(sequence, category, decimal(player), detail))
                        case _:
                            raise AdapterError("Invalid bridge event")
                result = Cursor(decimal(cursor), instance)
                if events and events[-1].sequence != result.sequence:
                    raise AdapterError("Invalid bridge cursor")
                return Batch(result, gap, tuple(events))
            case _:
                raise AdapterError("Bridge refused audit request")
    except (ValueError, UnicodeError, RecursionError):
        raise AdapterError("Invalid bridge response") from None


def bridge(config: Config, cursor: Cursor) -> Batch:
    """One read-only authenticated local request, with bounded framing and deadline."""
    request = json.dumps({"token": config.token, "action": "events", "after": cursor.sequence, "instance": cursor.instance}).encode() + b"\n"
    try:
        deadline = time.monotonic() + 3
        with socket.create_connection(("127.0.0.1", config.port), timeout=3) as connection:
            connection.sendall(request)
            raw = bytearray()
            while b"\n" not in raw:
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise AdapterError("Bridge deadline exceeded")
                connection.settimeout(remaining)
                chunk = connection.recv(min(8192, MAX_REPLY + 1 - len(raw)))
                if not chunk:
                    raise AdapterError("Bridge closed without response")
                raw.extend(chunk)
                if len(raw) > MAX_REPLY:
                    raise AdapterError("Bridge response exceeds size limit")
            return parse_batch(bytes(raw).split(b"\n", 1)[0])
    except OSError:
        raise AdapterError("Local audit bridge unavailable") from None


@dataclass(frozen=True, slots=True)
class Response:
    status: int
    remaining: str | None
    reset_after: str | None
    retry_after: str | None
    body: bytes


def https_post(url: str, payload: bytes) -> Response:
    """Default certificate verification, fixed Discord host, no redirects/proxies."""
    path = webhook_path(url)
    try:
        with closing(http.client.HTTPSConnection("discord.com", timeout=10, context=ssl.create_default_context())) as connection:
            connection.request("POST", path, body=payload, headers={"Content-Type": "application/json", "User-Agent": "LeonidaAudit/1.0"})
            with connection.getresponse() as response:
                body = response.read(65537)
                if len(body) > 65536:
                    raise AdapterError("Discord response exceeds size limit")
                return Response(response.status, response.getheader("X-RateLimit-Remaining"), response.getheader("X-RateLimit-Reset-After"), response.getheader("Retry-After"), body)
    except (OSError, http.client.HTTPException, ValueError):
        raise AdapterError("Webhook transport failed") from None


def retry_seconds(value: Json) -> float:
    try:
        delay = float(str(value))
        if not math.isfinite(delay) or not 0 <= delay <= 3600:
            raise AdapterError("Invalid Discord retry interval")
        return delay
    except ValueError:
        raise AdapterError("Invalid Discord retry interval") from None


class Delivery:
    """Synchronous one-message queue; retry only explicit rate-limit responses."""

    def __init__(self, config: Config, stop: threading.Event, transport: Callable[[str, bytes], Response] = https_post, now: Callable[[], float] = time.monotonic) -> None:
        self.config = config
        self.stop = stop
        self.transport = transport
        self.now = now
        self.next = 0.0

    def send(self, content: str) -> None:
        payload = json.dumps({"content": content, "allowed_mentions": {"parse": []}}, ensure_ascii=True).encode()
        for _ in range(4):
            if self.stop.wait(max(0.0, self.next - self.now())):
                raise AdapterError("Webhook worker stopped")
            response = self.transport(self.config.webhook, payload)
            if response.status == 429:
                try:
                    body: Json = json.loads(response.body)
                    match body:
                        case {"retry_after": delay}:
                            seconds = retry_seconds(delay)
                        case _:
                            seconds = retry_seconds(response.retry_after)
                except (ValueError, UnicodeError, RecursionError):
                    seconds = retry_seconds(response.retry_after)
                self.next = self.now() + seconds
                continue
            if not 200 <= response.status < 300:
                raise AdapterError("Webhook delivery refused")
            if response.remaining == "0":
                self.next = self.now() + retry_seconds(response.reset_after)
            return
        raise AdapterError("Webhook retry budget exhausted")


class Worker:
    """Advance only through successfully delivered complete chunks; retain bounded state."""

    def __init__(self, config: Config, delivery: Delivery, read: Callable[[Config, Cursor], Batch] = bridge) -> None:
        self.config = config
        self.delivery = delivery
        self.read = read
        self.cursor = Cursor()

    def poll(self) -> None:
        batch = self.read(self.config, self.cursor)
        if batch.gap:
            print("Audit gap or server restart; consult server logs.", file=sys.stderr, flush=True)
        if self.cursor.instance != batch.cursor.instance:
            self.cursor = Cursor("0", batch.cursor.instance)
        content = ""
        last = self.cursor
        for event in batch.events:
            line = event.line()
            if len((content + line).encode("utf-16-le")) // 2 > 1900:
                self.delivery.send(content)
                self.cursor = last
                content = ""
            content += line
            last = Cursor(event.sequence, batch.cursor.instance)
        if content:
            self.delivery.send(content)
        self.cursor = batch.cursor


def main() -> int:
    try:
        config = Config.load(os.environ)
    except AdapterError:
        print("Webhook configuration unavailable or invalid.", file=sys.stderr)
        return 1
    stop = threading.Event()

    def shutdown(_signum: int, _frame: FrameType | None) -> None:
        stop.set()

    signal.signal(signal.SIGINT, shutdown)
    signal.signal(signal.SIGTERM, shutdown)
    worker = Worker(config, Delivery(config, stop))
    delay = 1
    while not stop.is_set():
        try:
            worker.poll()
            delay = 1
        except AdapterError:
            print("Audit delivery unavailable; reconnecting with bounded backoff.", file=sys.stderr, flush=True)
            delay = min(delay * 2, 30)
        stop.wait(delay)
    return 0


if __name__ == "__main__":
    sys.exit(main())
