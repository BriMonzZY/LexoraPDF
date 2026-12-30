"""Isolated HTTPS Chat Completions fixture. The temporary CA is scoped to the child process."""

from contextlib import contextmanager
from datetime import datetime, timedelta, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from ipaddress import ip_address
import json
from pathlib import Path
import ssl
import tempfile
from threading import Thread
import time

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.x509.oid import NameOID

TOKEN = "local-fixture-credential"
MODEL = "fixture-chat"
LINES = {
    "A page is a sequence of small decisions.": "一个页面由许多细小的设计决定构成。",
    "Each line gives the eye a place to land.": "每行文字都为视线提供了落点。",
    "page": "页面",
    "Left column only.": "仅限左栏。",
    "Keep these lines together.": "请将这几行保留在一起。",
    "Read from top to bottom.": "从上到下阅读。",
    "Right column only.": "仅限右栏。",
    "Separate reading order.": "本栏有独立的阅读顺序。",
    "Start a new paragraph.": "另起一段。",
    "沿着左栏阅读第一行。": "Read the first line in the left column.",
    "第二行仍在同一栏。": "The second line stays in the same column.",
}


def certificates(folder):
    name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "Lexora local tests")])
    now = datetime.now(timezone.utc)
    ca = ec.generate_private_key(ec.SECP256R1())
    leaf = ec.generate_private_key(ec.SECP256R1())

    def issue(subject, key, is_ca):
        builder = (
            x509.CertificateBuilder()
            .subject_name(subject)
            .issuer_name(name)
            .public_key(key.public_key())
            .serial_number(x509.random_serial_number())
            .not_valid_before(now - timedelta(minutes=10))
            .not_valid_after(now + timedelta(hours=2))
            .add_extension(x509.BasicConstraints(ca=is_ca, path_length=None), critical=True)
        )
        if not is_ca:
            builder = builder.add_extension(
                x509.SubjectAlternativeName([x509.IPAddress(ip_address("127.0.0.1"))]),
                critical=False,
            )
        return builder.sign(ca, hashes.SHA256()).public_bytes(serialization.Encoding.PEM)

    root = folder / "root.pem"
    root.write_bytes(issue(name, ca, True))
    server = folder / "localhost.pem"
    server.write_bytes(
        issue(x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "localhost")]), leaf, False)
        + leaf.private_bytes(
            serialization.Encoding.PEM,
            serialization.PrivateFormat.PKCS8,
            serialization.NoEncryption(),
        )
    )
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(server)
    server.unlink()
    return context, root


class Chat(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        self.server.update_calls.append((
            self.path, "Authorization" in self.headers,
            self.headers.get("User-Agent"), self.headers.get("Accept"),
        ))
        if self.path == "/releases/assets/42" and self.server.package is not None:
            data = self.server.package
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            mid = len(data) // 2
            self.wfile.write(data[:mid])
            time.sleep(self.server.package_delay)
            self.wfile.write(data[mid:])
            return
        if not self.server.releases:
            self.respond(404, {})
            return
        status, release = self.server.releases.pop(0)
        time.sleep(0.4)
        self.respond(status, release)

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        authorized = self.headers.get("Authorization") == "Bearer " + TOKEN
        self.server.calls.append((self.path, authorized, body))
        text = body["messages"][1]["content"]
        if not authorized:
            self.respond(401, {"error": {"message": "private-diagnostic " + text}})
            return
        if body["model"] == "redirect":
            self.send_response(307)
            self.send_header("Location", "/must-not-follow")
            self.end_headers()
            return
        if self.server.delay:
            time.sleep(1.8 if self.server.slow_first and len(self.server.calls) == 1 else 0.2)
        output = self.server.reply or "\n".join(
            LINES.get(line.strip(), "测试段落") for line in text.splitlines() if line.strip()
        )
        self.respond(200, {
            "choices": [{"message": {"role": "assistant", "content": output},
                         "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 12, "completion_tokens": 5, "total_tokens": 17},
        })

    def respond(self, status, value):
        data = json.dumps(value).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        try:
            self.wfile.write(data)
        except (BrokenPipeError, ConnectionResetError, ssl.SSLError):
            pass  # A dismissed window can terminate an in-flight request.


@contextmanager
def local_chat(*, slow_first=False, delay=True, reply=None):
    with tempfile.TemporaryDirectory() as temp:
        tls, root = certificates(Path(temp))
        with ThreadingHTTPServer(("127.0.0.1", 0), Chat) as server:
            server.calls = []
            server.releases = []
            server.update_calls = []
            server.package = None
            server.package_delay = 0
            server.reply = reply
            server.delay = delay
            server.slow_first = slow_first
            server.socket = tls.wrap_socket(server.socket, server_side=True)
            server.base_url = f"https://127.0.0.1:{server.server_port}/v1"
            server.env = {"SSL_CERT_FILE": str(root), "NO_PROXY": "127.0.0.1"}
            worker = Thread(target=server.serve_forever, daemon=True)
            worker.start()
            try:
                yield server
            finally:
                server.shutdown()
                worker.join()


def assert_request(call, *, model=MODEL, authenticated=True):
    path, authorized, body = call
    assert path == "/v1/chat/completions" and authorized == authenticated
    assert set(body) == {"messages", "model", "stream"}
    assert body["model"] == model and body["stream"] is False
    assert [m["role"] for m in body["messages"]] == ["system", "user"]
    assert all(set(m) == {"role", "content"} for m in body["messages"])
    assert TOKEN not in str(body) and ".pdf" not in str(body)
    return body["messages"][1]["content"]
