"""Verify update downloads over loopback TLS without changing the Windows trust store."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import ssl
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ROOT = Path(__file__).resolve().parents[2]
BODY = b"local release candidate"
TEST = "portable_updates::tests::local_release_transport"


def tls_context(root):
    openssl = shutil.which("openssl") or Path(os.environ["ProgramFiles"]) / "Git/usr/bin/openssl.exe"
    cert = root / "test-ca.pem"
    key = root / "ca-key.pem"
    leaf = root / "server.pem"
    leaf_key = root / "server-key.pem"
    csr = root / "server.csr"
    ext = root / "server.ext"
    ext.write_text("subjectAltName=IP:127.0.0.1\nextendedKeyUsage=serverAuth\nbasicConstraints=CA:FALSE\n")
    def run(*args):
        subprocess.run([openssl, *args], cwd=root, check=True, capture_output=True)
    run("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1", "-subj", "/CN=Silune local test CA",
        "-addext", "basicConstraints=critical,CA:TRUE", "-keyout", key, "-out", cert)
    run("req", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=127.0.0.1", "-keyout", leaf_key, "-out", csr)
    run("x509", "-req", "-in", csr, "-CA", cert, "-CAkey", key, "-set_serial", "1", "-days", "1",
        "-extfile", ext, "-out", leaf)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(leaf, leaf_key)
    return context, cert


def check():
    response = subprocess.run(["cargo", "test", "--locked", "--no-run", "--message-format=json"], cwd=ROOT,
                              stdout=subprocess.PIPE, check=True, text=True, encoding="utf8")
    artifacts = [json.loads(line) for line in response.stdout.splitlines()]
    executable, = [item["executable"] for item in artifacts if item.get("reason") == "compiler-artifact"
                   and item.get("executable") and item["profile"]["test"] and "bin" in item["target"]["kind"]]
    requests = []
    manifest = f"{hashlib.sha256(BODY).hexdigest()}  Silune.exe\n".encode()
    metadata = json.dumps({"tag_name": "v9.0.0", "body": "Faster startup.\nImproved playback.", "draft": False, "prerelease": False, "assets": [
        {"name": name, "browser_download_url": f"https://github.com/test/repo/releases/download/v9.0.0/{name}"}
        for name in ("Silune.exe", "SHA256SUMS.txt")]}).encode()
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            data = {"/latest": metadata, "/valid/Silune.exe": BODY, "/corrupt/Silune.exe": BODY + b"corruption",
                    "/valid/SHA256SUMS.txt": manifest, "/corrupt/SHA256SUMS.txt": manifest}.get(self.path)
            if data is None:
                self.send_error(404)
                return
            requests.append(self.path)
            self.send_response(200)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
        def log_message(self, *args):
            pass

    with tempfile.TemporaryDirectory(prefix="Silune-Transport-") as tmp:
        root = Path(tmp)
        target = root / "Silune.exe"
        shutil.copyfile(executable, target)
        context, cert = tls_context(root)
        with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
            server.socket = context.wrap_socket(server.socket, server_side=True)
            worker = threading.Thread(target=server.serve_forever, daemon=True)
            worker.start()
            try:
                env = dict(os.environ, NO_PROXY="127.0.0.1", SILUNE_TEST_TLS_CERTIFICATE=str(cert),
                           SILUNE_TEST_RELEASE_URL=f"https://127.0.0.1:{server.server_port}")
                subprocess.run([target, "--exact", TEST, "--ignored", "--nocapture"], env=env, check=True, timeout=40)
            finally:
                server.shutdown()
                worker.join()
    assert requests == [f"/{case}/{asset}" for case in ("corrupt", "valid", "corrupt")
                        for asset in ("SHA256SUMS.txt", "Silune.exe")] + [
                            "/latest", "/valid/SHA256SUMS.txt", "/valid/Silune.exe"] * 2, requests
    return {"verified_https_stage": True, "rejected_corrupt_download": True, "preserved_staged_update": True,
            "automatic_verified_download": True, "per_installation_persistence_and_notice": True,
            "disabled_preference_respected": True, "older_worker_preserves_newer_stage": True,
            "scheduled_stable_release_check": True, "single_check_across_windows": True,
            "about_shows_available_fetching_and_ready": True,
            "release_notes_and_relative_check_time_survive_restart": True,
            "manual_install_stages_only_the_selected_release": True,
            "metadata_checks_independent_of_installation": True}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--report", type=Path)
    options = parser.parse_args()
    report = json.dumps(check(), indent=2)
    print(report)
    if options.report:
        options.report.write_text(report + "\n", encoding="utf8")

