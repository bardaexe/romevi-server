# /// script
# requires-python = ">=3.12"
# dependencies = []
# ///
# How to run: python3 -m unittest -v test_webhook.py
"""Offline fixtures only: synthetic credentials, local sockets, mocked HTTPS."""
import io
import json
import socket
import ssl
import subprocess
import sys
import tempfile
import threading
import unittest
from contextlib import redirect_stderr
from pathlib import Path
from unittest.mock import Mock, patch

from webhook import AdapterError, Batch, Config, Cursor, Delivery, Event, Response, Worker, bridge, https_post, parse_batch, webhook_path

URL = "https://discord.com/api/webhooks/1/" + "fixture" * 5
CONFIG = Config(46070, "fixture" * 6, URL)


def response(status=200, body=b"{}", remaining=None, reset=None, retry=None):
    return Response(status, remaining, reset, retry, body)


class WebhookTests(unittest.TestCase):
    def test_executable_fails_cleanly_without_private_configuration(self):
        # Given no private environment; when the actual entry point runs; then startup fails without a traceback or secret.
        result = subprocess.run([sys.executable, "-B", str(Path(__file__).with_name("webhook.py"))], env={}, capture_output=True, text=True, timeout=5, check=False)
        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stdout, "")
        self.assertNotIn("Traceback", result.stderr)

    def test_private_configuration_and_repr_do_not_expose_secrets(self):
        # Given a synthetic private JSON file and environment.
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "private.json"
            path.write_text(json.dumps({"webhookUrl": URL}), encoding="utf-8")
            env = {"LEONIDA_DISCORD_PRIVATE_CONFIG": str(path), "DARNER_ADMIN_PORT": "46070", "DARNER_ADMIN_TOKEN": CONFIG.token}
            # When loaded, then exact private values remain usable but absent from repr.
            config = Config.load(env)
        self.assertEqual(config.webhook, URL)
        self.assertNotIn(URL, repr(config))
        self.assertNotIn(CONFIG.token, repr(config))

    def test_rejects_noncanonical_or_redirecting_webhook_destinations(self):
        # Given destinations which could disclose a webhook or bypass TLS.
        candidates = [URL.replace("discord.com", "example.invalid"), URL.replace("https:", "http:"), URL + "?wait=true", URL + "#secret", URL.replace("discord.com", "discord.com:443"), URL.replace("discord.com", "user@discord.com"), URL.replace("discord.com", "discord.com.evil.invalid")]
        # When validated, then each is rejected before transport.
        for candidate in candidates:
            with self.subTest(candidate=candidate), self.assertRaises(AdapterError):
                webhook_path(candidate)

    def test_bridge_uses_loopback_authenticated_read_only_wire(self):
        # Given an actual ephemeral loopback socket and protocol fixture.
        received = []
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            listener.listen(1)
            listener.settimeout(3)

            def serve():
                connection, _ = listener.accept()
                with connection, connection.makefile("rb") as source:
                    received.append(json.loads(source.readline(8192)))
                    connection.sendall(b'{"ok":true,"result":{"instance":"fixture","cursor":"0","gap":false,"events":[]}}\n')

            thread = threading.Thread(target=serve)
            thread.start()
            # When polling through the real socket, then only events are requested with the configured token.
            batch = bridge(Config(listener.getsockname()[1], CONFIG.token, URL), Cursor())
            thread.join(3)
        self.assertFalse(thread.is_alive())
        self.assertEqual(batch.cursor.instance, "fixture")
        self.assertEqual(received[0]["action"], "events")
        self.assertEqual(received[0]["token"], CONFIG.token)

    def test_bridge_rejects_oversized_response(self):
        # Given a local socket fake emitting more than the maximum frame.
        stream = Mock()
        stream.__enter__ = Mock(return_value=stream)
        stream.__exit__ = Mock(return_value=False)
        stream.recv.side_effect = lambda size: b"x" * size
        # When read, then bounded buffering rejects the response.
        with patch("webhook.socket.create_connection", return_value=stream), self.assertRaisesRegex(AdapterError, "size limit"):
            bridge(CONFIG, Cursor())

    def test_batch_preserves_u64_and_rejects_invalid_order(self):
        # Given decimal-string IDs above JavaScript's safe integer range.
        event = {"sequence": "18446744073709551615", "category": "refused", "player": "18446744073709551615", "detail": "fixture"}
        raw = {"ok": True, "result": {"instance": "fixture", "cursor": event["sequence"], "gap": False, "events": [event]}}
        # When parsed, then exact values survive.
        batch = parse_batch(json.dumps(raw).encode())
        self.assertEqual(batch.events[0].player, "18446744073709551615")
        raw["result"]["events"].append(event)
        with self.assertRaises(AdapterError):
            parse_batch(json.dumps(raw).encode())

    def test_delivery_suppresses_mentions_and_waits_for_rate_limit(self):
        # Given a rate-limit response followed by success.
        stop = threading.Event()
        transport = Mock(side_effect=[response(429, b'{"retry_after":2.5}'), response()])
        delivery = Delivery(CONFIG, stop, transport, now=lambda: 0)
        # When delivered, then retry timing follows Discord and mentions remain suppressed.
        with patch.object(stop, "wait", return_value=False) as wait:
            delivery.send("@everyone fixture")
        self.assertEqual(wait.call_args_list[1].args, (2.5,))
        self.assertEqual(transport.call_count, 2)
        self.assertEqual(json.loads(transport.call_args.args[1])["allowed_mentions"], {"parse": []})

    def test_retry_after_header_is_used_for_non_json_rate_limit(self):
        # Given an HTML 429 with a numeric Retry-After header.
        stop = threading.Event()
        transport = Mock(side_effect=[response(429, b"unavailable", retry="1.25"), response()])
        # When delivered, then header timing is respected.
        with patch.object(stop, "wait", return_value=False) as wait:
            Delivery(CONFIG, stop, transport, now=lambda: 0).send("fixture")
        self.assertEqual(wait.call_args_list[1].args, (1.25,))

    def test_successful_bucket_exhaustion_delays_next_message(self):
        # Given a successful response with no remaining bucket capacity.
        stop = threading.Event()
        transport = Mock(side_effect=[response(remaining="0", reset="4"), response()])
        delivery = Delivery(CONFIG, stop, transport, now=lambda: 0)
        with patch.object(stop, "wait", return_value=False) as wait:
            delivery.send("first")
            # When the next message is sent, then it waits for the supplied bucket reset.
            delivery.send("second")
        self.assertEqual(wait.call_args_list[1].args, (4.0,))

    def test_rate_limit_retry_budget_is_bounded(self):
        # Given persistent rate limiting with immediate retries.
        transport = Mock(return_value=response(429, b'{"retry_after":0}'))
        # When delivery exhausts its budget, then exactly four attempts occurred.
        with self.assertRaises(AdapterError):
            Delivery(CONFIG, threading.Event(), transport).send("fixture")
        self.assertEqual(transport.call_count, 4)

    def test_invalid_rate_limit_duration_is_rejected(self):
        # Given invalid or unbounded retry durations; when delivered; then a second request is never issued.
        for delay in (-1, 3601, "NaN", "Infinity", None):
            with self.subTest(delay=delay):
                transport = Mock(return_value=response(429, json.dumps({"retry_after": delay}).encode()))
                with self.assertRaises(AdapterError):
                    Delivery(CONFIG, threading.Event(), transport).send("fixture")
                self.assertEqual(transport.call_count, 1)

    def test_redirect_and_ambiguous_server_failure_are_not_retried(self):
        # Given a redirect or server failure; when delivered; then no followup transport occurs.
        for status in (301, 302, 307, 308, 500):
            with self.subTest(status=status):
                transport = Mock(return_value=response(status))
                with self.assertRaises(AdapterError):
                    Delivery(CONFIG, threading.Event(), transport).send("fixture")
                self.assertEqual(transport.call_count, 1)

    def test_https_transport_uses_verified_tls_fixed_host_and_no_auth_header(self):
        # Given a mocked HTTPS connection at the network boundary.
        connection = Mock()
        reply = Mock(status=200)
        reply.__enter__ = Mock(return_value=reply)
        reply.__exit__ = Mock(return_value=False)
        reply.read.return_value = b"{}"
        reply.getheader.return_value = None
        connection.getresponse.return_value = reply
        # When sending, then certificate verification remains enabled and the URL secret is only the request path.
        with patch("webhook.http.client.HTTPSConnection", return_value=connection) as constructor:
            https_post(URL, b"{}")
        self.assertEqual(constructor.call_args.args, ("discord.com",))
        self.assertEqual(constructor.call_args.kwargs["context"].verify_mode, ssl.CERT_REQUIRED)
        self.assertEqual(constructor.call_args.kwargs["timeout"], 10)
        self.assertTrue(connection.request.call_args.args[1].endswith("?wait=true"))
        self.assertNotIn("Authorization", connection.request.call_args.kwargs["headers"])
        connection.close.assert_called_once()

    def test_transport_exception_is_redacted(self):
        # Given a transport exception containing credentials; when surfaced; then only a fixed error escapes.
        with patch("webhook.http.client.HTTPSConnection", side_effect=OSError(URL)), self.assertRaises(AdapterError) as caught:
            https_post(URL, b"{}")
        self.assertNotIn(URL, str(caught.exception))
        self.assertEqual(str(caught.exception), "Webhook transport failed")

    def test_full_batch_is_chunked_without_losing_events(self):
        # Given 128 events exceeding Discord's single-message limit.
        events = tuple(Event(str(i), "refused", "1", "x" * 256) for i in range(1, 129))
        delivery = Mock()
        worker = Worker(CONFIG, delivery, lambda _config, _cursor: Batch(Cursor("128", "instance"), False, events))
        # When polling, then every event reaches a bounded complete message.
        worker.poll()
        messages = [call.args[0] for call in delivery.send.call_args_list]
        self.assertTrue(all(len(message.encode("utf-16-le")) // 2 <= 1900 for message in messages))
        self.assertEqual(sum(len(message.splitlines()) for message in messages), 128)
        self.assertEqual(worker.cursor, Cursor("128", "instance"))

    def test_failed_chunk_keeps_last_successful_cursor(self):
        # Given multiple chunks with a failure on the second send.
        events = tuple(Event(str(i), "refused", "1", "x" * 256) for i in range(1, 21))
        delivery = Mock()
        delivery.send.side_effect = [None, AdapterError("fixture failure")]
        worker = Worker(CONFIG, delivery, lambda _config, _cursor: Batch(Cursor("20", "instance"), False, events))
        # When the second delivery fails, then only the first chunk is acknowledged locally.
        with self.assertRaises(AdapterError):
            worker.poll()
        delivered = delivery.send.call_args_list[0].args[0].splitlines()
        self.assertEqual(worker.cursor.sequence, str(len(delivered)))

    def test_restart_resets_instance_before_failed_delivery(self):
        # Given an old process cursor and a restarted server with new events.
        delivery = Mock()
        delivery.send.side_effect = AdapterError("fixture failure")
        worker = Worker(CONFIG, delivery, lambda _config, _cursor: Batch(Cursor("1", "new"), True, (Event("1", "join", "1", "fixture"),)))
        worker.cursor = Cursor("100", "old")
        # When delivery fails after restart detection, then the next poll cannot skip early new events.
        with redirect_stderr(io.StringIO()), self.assertRaises(AdapterError):
            worker.poll()
        self.assertEqual(worker.cursor, Cursor("0", "new"))


if __name__ == "__main__":
    unittest.main()
