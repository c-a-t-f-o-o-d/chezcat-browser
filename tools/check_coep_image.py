"""Run a bounded two-origin native COEP image fetch and paint probe."""

from __future__ import annotations

import argparse
import http.server
import json
import pathlib
import subprocess
import sys
import tempfile
import threading

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import check_background_harness as pixels

TARGET = bytes((19, 47, 83, 101, 137, 173, 211, 37, 71, 251, 113, 17,
                61, 157, 229, 149, 23, 197, 7, 181, 127, 97, 241, 53,
                223, 89, 163, 43, 199, 11, 131, 67, 239, 179, 151, 29,
                31, 109, 193, 167, 227, 73, 109, 13, 211, 241, 59, 139))
CONTROL = bytes((value ^ 0x55 for value in TARGET))
CASES = ("grant", "grant-corp-only", "same-site", "same-site-corp-only",
         "missing", "same-origin", "duplicate", "redirect",
         "redirect-corp-only", "redirect-deny")


class Origin:
    def __init__(self, role: str, serve):
        self.role, self.records = role, []
        owner = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                owner.records.append({
                    "path": self.path,
                    "cookie": bool(self.headers.get("Cookie")),
                    "authorization": bool(self.headers.get("Authorization")),
                    "origin": bool(self.headers.get("Origin")),
                    "referer": bool(self.headers.get("Referer")),
                })
                status, mime, body, fields = serve(owner, self.path)
                self.send_response(status)
                self.send_header("Content-Type", mime)
                self.send_header("Content-Length", str(len(body)))
                self.send_header("Cache-Control", "no-store")
                self.send_header("Connection", "close")
                for name, value in fields:
                    self.send_header(name, value)
                self.end_headers()
                self.wfile.write(body)
                self.close_connection = True

            def log_message(self, *_):
                pass

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://localhost:{self.server.server_port}"
        self.thread = threading.Thread(target=self.server.serve_forever,
                                       kwargs={"poll_interval": 0.05})

    def start(self):
        self.thread.start()

    def close(self):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=3)
        assert not self.thread.is_alive()


def image(data: bytes) -> bytes:
    return b"P6\n4 4\n255\n" + data


def run_case(exe: pathlib.Path, folder: pathlib.Path, case: str, phase: str):
    page = b""

    def serve(origin: Origin, path: str):
        if origin.role == "page":
            if path == "/":
                return 200, "text/html", page, [
                    ("Cross-Origin-Embedder-Policy", "require-corp"),
                    ("Content-Security-Policy",
                     f"img-src 'self' localhost:{asset.server.server_port}"),
                ]
            if path == "/control.ppm":
                return 200, "image/x-portable-pixmap", image(CONTROL), []
        else:
            if path == "/redirect.ppm":
                fields = [("Location", asset.url + "/final.ppm"),
                          ("Cross-Origin-Resource-Policy", "cross-origin")]
                if case != "redirect-corp-only":
                    fields.append(("Access-Control-Allow-Origin", "*"))
                return 302, "text/plain", b"", fields
            if path in ("/target.ppm", "/final.ppm"):
                corp = {
                    "grant": [("Cross-Origin-Resource-Policy", "cross-origin")],
                    "grant-corp-only": [("Cross-Origin-Resource-Policy", "cross-origin")],
                    "same-site": [("Cross-Origin-Resource-Policy", "same-site")],
                    "same-site-corp-only": [("Cross-Origin-Resource-Policy", "same-site")],
                    "missing": [],
                    "same-origin": [("Cross-Origin-Resource-Policy", "same-origin")],
                    "duplicate": [("Cross-Origin-Resource-Policy", "cross-origin"),
                                  ("Cross-Origin-Resource-Policy", "cross-origin")],
                    "redirect": [("Cross-Origin-Resource-Policy", "cross-origin")],
                    "redirect-corp-only": [("Cross-Origin-Resource-Policy", "cross-origin")],
                    "redirect-deny": [("Cross-Origin-Resource-Policy", "same-origin")],
                }[case]
                fields = list(corp)
                if not case.endswith("corp-only"):
                    fields.append(("Access-Control-Allow-Origin", "*"))
                return 200, "image/x-portable-pixmap", image(TARGET), fields
        return 404, "text/plain", b"missing", []

    document = Origin("page", serve)
    asset = Origin("asset", serve)
    suffix = "redirect.ppm" if case.startswith("redirect") else "target.ppm"
    page = (f"<!doctype html><title>COEP image {case}</title>"
            f"<img id=control src=/control.ppm>"
            f"<img id=target src='{asset.url}/{suffix}'>").encode()
    script = folder / "input.tsv"
    script.write_text("wait\t700\nsnapshot\tchecked\n", encoding="utf-8", newline="\n")
    out = folder / "app"
    try:
        document.start()
        asset.start()
        result = subprocess.run(
            [str(exe), document.url + "/", "--dev-input-script", str(script),
             "--dev-input-output", str(out), "--no-profile", "--no-javascript",
             "--images"], text=True, capture_output=True, timeout=45, cwd=ROOT)
        assert result.returncode == 0, (case, result.stderr[-1200:])
        pictures = list(out.glob("*-checked.ppm"))
        activities = list(out.glob("*-checked.activity.txt"))
        assert len(pictures) == len(activities) == 1, (case, list(out.glob("*")))
        activity = activities[0].read_text(encoding="utf-8")
        assert "Stage paired_ppm_written=1" in activity
        width, height, rgb = pixels.ppm(pictures[0].read_bytes())
        control = pixels.find_control(rgb, width, height, CONTROL)
        target = pixels.find_control(rgb, width, height, TARGET)
        assert len(control) == 1, (case, "control did not paint", control)
        expected = phase == "candidate" and case in (
            "grant", "grant-corp-only", "same-site", "same-site-corp-only",
            "redirect", "redirect-corp-only")
        assert len(target) == int(expected), (case, "target paint", target, expected)
        paths = [row["path"] for row in asset.records]
        if phase == "baseline":
            assert paths == [], (case, "baseline contacted asset", paths)
        else:
            expected_paths = (["/redirect.ppm", "/final.ppm"] if case.startswith("redirect")
                              else ["/target.ppm"])
            assert paths == expected_paths, (case, paths, expected_paths)
            assert all(not any(row[field] for field in
                               ("cookie", "authorization", "origin", "referer"))
                       for row in asset.records), (case, "credential leak", asset.records)
        return {"case": case, "painted": bool(target), "control_painted": True,
                "asset_paths": paths, "credentials_omitted": True}
    finally:
        document.close()
        asset.close()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--browser", type=pathlib.Path, required=True)
    parser.add_argument("--phase", choices=("baseline", "candidate"), required=True)
    args = parser.parse_args()
    exe = args.browser.resolve()
    assert exe.is_file()
    with tempfile.TemporaryDirectory(prefix="chezcat-coep-image-") as temp:
        root = pathlib.Path(temp)
        results = []
        for case in CASES:
            folder = root / case
            folder.mkdir()
            results.append(run_case(exe, folder, case, args.phase))
            print(json.dumps(results[-1], sort_keys=True), flush=True)
        print(json.dumps({"phase": args.phase, "passed": len(results),
                          "source": str(ROOT)}, sort_keys=True))


if __name__ == "__main__":
    main()
