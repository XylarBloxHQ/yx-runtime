import gzip
import hashlib
import io
import platform
import sys
import tarfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

VERSION = "99.0.0"
PROGRAM = f"#!/bin/sh\necho 'yx {VERSION} (test)'\n".encode()
ARCHIVE = f"yx-linux-{platform.machine()}.tar.gz"


def packed():
    tape = io.BytesIO()
    with tarfile.open(fileobj=tape, mode="w", format=tarfile.GNU_FORMAT) as archive:
        for name, content in [("README", b"x" * 700), ("yx", PROGRAM)]:
            entry = tarfile.TarInfo(name)
            entry.size = len(content)
            archive.addfile(entry, io.BytesIO(content))
    return gzip.compress(tape.getvalue())


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        base = f"http://127.0.0.1:{self.server.server_port}"
        folder = f"/download/v{VERSION}/{ARCHIVE}"
        archive = packed()
        damaged = "damaged" in sys.argv
        checksum = "0" * 64 if damaged else hashlib.sha256(archive).hexdigest()
        body = {folder: archive, f"{folder}.sha256": f"{checksum}  {ARCHIVE}\n".encode()}
        if self.path == "/latest":
            self.send_response(302)
            self.send_header("Location", f"{base}/tag/v{VERSION}")
            content = b""
        else:
            content = body.get(self.path)
            self.send_response(404 if content is None else 200)
        self.send_header("Content-Length", str(len(content or b"")))
        self.end_headers()
        self.wfile.write(content or b"")

    def log_message(self, *arguments):
        pass


server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
print(f"http://127.0.0.1:{server.server_port}", flush=True)
server.serve_forever()
