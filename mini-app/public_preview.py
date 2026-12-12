"""Read-only, crawler-friendly mirror of AstralWallet's public frontend."""
from gzip import compress
from html import escape
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import mimetypes
from pathlib import Path
import re
from urllib.parse import urlsplit

DIST = Path(__file__).resolve().parent / "dist"
MAIN_FILES = {"index.html", "astral.png", "coins.png", "app.js", "style.css"}
ROBOTS = b"User-agent: *\nAllow: /\nDisallow: /api/\n"
PREVIEW_POLICY = (
    "sandbox allow-scripts allow-forms; default-src 'none'; script-src 'self' 'unsafe-inline'; "
    "style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; "
    "media-src 'self' blob:; font-src 'self'; base-uri 'none'; form-action 'none'"
)
PAGE_POLICY = (
    "default-src 'none'; script-src 'self' https://telegram.org; style-src 'self'; "
    "img-src 'self'; connect-src 'self' https://data-api.binance.vision https://api.coingecko.com; frame-src 'self'; base-uri 'none'; form-action 'none'"
)


class PublicPreview(BaseHTTPRequestHandler):
    def do_HEAD(self):
        self.do_GET()

    def do_GET(self):
        path = urlsplit(self.path).path
        if path == "/robots.txt":
            self.publish(ROBOTS, "text/plain; charset=utf-8")
            return

        name = {"/": "index.html", "/motion": "motion/index.html", "/motion/": "motion/index.html"}.get(path, path.lstrip("/"))
        if name not in MAIN_FILES and not re.fullmatch(r"motion/(?:[A-Za-z0-9_-][A-Za-z0-9_.-]*/)*[A-Za-z0-9_-][A-Za-z0-9_.-]*", name):
            self.send_error(404)
            return

        file = (DIST / name).resolve()
        if not file.is_relative_to(DIST) or not file.is_file():
            self.send_error(404)
            return

        body = file.read_bytes()
        if name == "index.html":
            body = body.replace(b"__ASTRAL_BOT_USERNAME__", b"AstralWaltBot")
        elif name == "motion/index.html":
            items = json.loads((DIST / "motion/inventory.json").read_text())
            listing = "".join(
                f'<li><a href="{escape(item["preview"])}">{escape(item["name"])}</a>'
                f' <span>{escape(item["author"])}</span>'
                + (f'<p class="wallet-use">{escape(item["walletUse"])}</p>' if item.get("walletUse") else "")
                + "</li>"
                for item in items
            )
            body = body.replace(b'<ul id="inventory" class="inventory"></ul>',
                                f'<ul id="inventory" class="inventory">{listing}</ul>'.encode())

        mime = mimetypes.guess_type(file)[0] or "application/octet-stream"
        if mime.startswith("text/"):
            mime += "; charset=utf-8"
        preview = name == "motion/react.html" or name.startswith("motion/native/")
        cors = name.startswith("motion/bundles/") or file.suffix == ".woff2"
        self.publish(body, mime, PREVIEW_POLICY if preview else PAGE_POLICY, cors)

    def publish(self, body, mime, policy=PAGE_POLICY, cors=False):
        self.send_response(200)
        if len(body) > 1024 and "gzip" in self.headers.get("Accept-Encoding", "") and (
            mime.startswith("text/") or mime == "application/json"
        ):
            body = compress(body)
            self.send_header("Content-Encoding", "gzip")
        self.send_header("Vary", "Accept-Encoding")
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Content-Security-Policy", policy)
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Referrer-Policy", "no-referrer")
        if cors:
            self.send_header("Access-Control-Allow-Origin", "*")
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def log_message(self, format, *args):
        pass


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", 8791), PublicPreview).serve_forever()
