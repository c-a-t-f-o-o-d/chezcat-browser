#!/usr/bin/env python3
"""Exercise classic-script inclusion through the actual ChezCat App over TLS.

All HTML/JavaScript is original and both HTTPS origins are loopback peers. The
bundled test CA is supplied only through --trust-file; no trust store is changed.
Python's independent TLS server checks real request cookies and forbidden hits.
These checks do not establish compatibility with a live public search service.
"""

from __future__ import annotations

import argparse
from contextlib import contextmanager
import gzip
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import ssl
import subprocess
import tempfile
import threading


ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "tools" / "https-demo"
LARGE_SOURCE_BYTES = 16 * 1024 * 1024
SOURCE_LIMIT = 32 * 1024 * 1024


class Server(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, secure=True):
        self.records = []
        self.peer = None
        self.secure = secure
        self.lock = threading.Lock()
        super().__init__(("127.0.0.1", 0), Handler)
        if secure:
            context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            context.minimum_version = context.maximum_version = ssl.TLSVersion.TLSv1_2
            context.set_ciphers("ECDHE-RSA-AES128-GCM-SHA256")
            context.set_ecdh_curve("prime256v1")
            context.load_cert_chain(FIXTURES / "server-chain.pem", FIXTURES / "server-key.pem")
            context.set_alpn_protocols(["http/1.1"])
            self.socket = context.wrap_socket(self.socket, server_side=True)

    @property
    def origin(self):
        return f"{'https' if self.secure else 'http'}://localhost:{self.server_port}"


def dynamic(target, title, attribute="", fail=False, on_result=""):
    result = "error" if fail else "load"
    return f"""<!doctype html><html><head><title>Pending script</title></head><body>
<script nonce=Owner>
var delivered=0;var s=document.createElement('script');s.src={json.dumps(target)};
{attribute}
s.on{result}=function(){{
  if(document.cookie!=='owner=one')throw Error('cross-origin cookie mutation');
  if(s.textContent!=='')throw Error('network source inserted into DOM');
  {on_result}
  document.title={json.dumps(title)};
}};
s.on{'load' if fail else 'error'}=function(){{throw Error('unexpected script event');}};
document.head.appendChild(s);
</script></body></html>"""


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def do_GET(self):
        with self.server.lock:
            self.server.records.append({"path": self.path, "cookie": self.headers.get("Cookie", "")})
        status, mime, extra = 200, "text/html", []
        peer = self.server.peer.origin
        if self.path == "/parser":
            extra.append(("Set-Cookie", "owner=one; Secure; Path=/"))
            body = f"""<!doctype html><title>Parser pending</title><body>
<script src='{peer}/asset.js'></script><script>
if(remote!==7 || document.cookie!=='owner=one')throw Error('parser script or cookie policy');
document.title='Parser cross-origin OK';</script></body></html>"""
        elif self.path in ("/dynamic", "/redirect", "/csp-direct", "/csp-redirect",
                           "/cors", "/integrity", "/mime", "/large", "/oversize",
                           "/corp", "/corp-site-allow", "/corp-site-deny", "/corp-cross",
                           "/corp-redirect", "/coep", "/coep-credentialless", "/coep-same",
                           "/coep-report", "/coep-corp-cross", "/coep-cors-grant",
                           "/coep-corp-redirect", "/coep-duplicate", "/coep-cors-deny",
                           "/coep-credentialless-cors-grant", "/coep-credentialless-cors-deny",
                           "/coep-credentialless-mime", "/redirect-downgrade"):
            extra.append(("Set-Cookie", "owner=one; Secure; Path=/"))
            target, title, attribute, fail = peer + "/asset.js", "Dynamic cross-origin OK", "", False
            on_result = ""
            if self.path == "/redirect":
                target, title = "/leave.js", "Redirect credentials OK"
            elif self.path.startswith("/csp-"):
                extra.append(("Content-Security-Policy", "script-src 'self' 'nonce-Owner'"))
                target = "/leave.js" if self.path.endswith("redirect") else peer + "/forbidden.js"
                title, fail = "CSP refusal OK", True
            elif self.path == "/cors":
                attribute, title, fail = "s.crossOrigin='anonymous';", "CORS refusal OK", True
            elif self.path == "/integrity":
                attribute, title, fail = "s.integrity='sha256-unimplemented';", "Integrity refusal OK", True
            elif self.path == "/mime":
                target, title, fail = peer + "/not-js.js", "MIME refusal OK", True
            elif self.path == "/large":
                target, title = peer + "/large.js", "Large script OK"
                on_result = "if(largeSourceAccepted!==1)throw Error('script tail did not run');"
            elif self.path == "/oversize":
                target, title, fail = peer + "/oversize.js", "Source limit OK", True
                on_result = "if(typeof largeSourceStarted!=='undefined')throw Error('partial script ran');"
            elif self.path == "/corp":
                target, title, fail = peer + "/corp.js", "CORP refusal OK", True
            elif self.path in ("/corp-site-allow", "/corp-site-deny"):
                target, title = peer + "/corp-site.js", "CORP same-site OK"
                if self.path.endswith("deny"):
                    target, title, fail = target.replace("localhost", "127.0.0.1"), "CORP site refusal OK", True
            elif self.path == "/corp-cross":
                target, title = peer + "/corp-cross.js", "CORP cross-origin OK"
            elif self.path == "/corp-redirect":
                target, title, fail = peer + "/corp-bounce.js", "CORP redirect refusal OK", True
            elif self.path in ("/coep", "/coep-credentialless", "/coep-same", "/coep-report", "/coep-corp-cross", "/coep-cors-grant",
                               "/coep-corp-redirect", "/coep-duplicate", "/coep-cors-deny",
                               "/coep-credentialless-cors-grant", "/coep-credentialless-cors-deny", "/coep-credentialless-mime"):
                header = "Cross-Origin-Embedder-Policy-Report-Only" if self.path.endswith("report") else "Cross-Origin-Embedder-Policy"
                extra.append((header, "credentialless" if self.path.startswith("/coep-credentialless") else "require-corp"))
                if self.path == "/coep-corp-cross":
                    target, title = peer + "/corp-cross.js", "COEP CORP cross-origin OK"
                elif self.path == "/coep-cors-grant":
                    target, title, attribute = peer + "/cors-granted.js", "COEP CORS cross-origin OK", "s.crossOrigin='anonymous';"
                elif self.path == "/coep-credentialless":
                    target, title = peer + "/asset.js", "Credentialless no-CORS cross-origin OK"
                elif self.path == "/coep-credentialless-mime":
                    target, title, fail = peer + "/not-js.js", "Credentialless MIME refusal OK", True
                elif self.path == "/coep-credentialless-cors-grant":
                    target, title, attribute = peer + "/cors-granted.js", "Credentialless CORS cross-origin OK", "s.crossOrigin='anonymous';"
                elif self.path == "/coep-credentialless-cors-deny":
                    attribute, title, fail = "s.crossOrigin='anonymous';", "Credentialless CORS refusal OK", True
                elif self.path == "/coep-cors-deny":
                    attribute, title, fail = "s.crossOrigin='anonymous';", "COEP CORS refusal OK", True
                elif self.path == "/coep-corp-redirect":
                    target, title, fail = "/leave.js", "COEP redirect refusal OK", True
                elif self.path == "/coep-duplicate":
                    target, title, fail = peer + "/corp-duplicate.js", "COEP duplicate refusal OK", True
                elif self.path == "/coep-same":
                    target, title = "/same.js", "COEP same-origin OK"
                elif self.path == "/coep-report":
                    title = "COEP report-only OK"
                else:
                    title, fail = "COEP refusal OK", True
            elif self.path == "/redirect-downgrade":
                target, title, fail = peer + "/downgrade.js", "Downgrade redirect refusal OK", True
            body = dynamic(target, title, attribute, fail, on_result)
        elif self.path == "/parser-csp-redirect":
            extra.append(("Content-Security-Policy", "script-src 'self' 'nonce-Owner'"))
            body = "<title>Parser CSP pending</title><script src=/leave.js></script><script nonce=Owner>document.title='Parser CSP redirect OK';</script>"
        elif self.path == "/parser-large":
            body = f"""<title>Parser source pending</title><script src='{peer}/large.js'></script><script>
if(largeSourceStarted===1 && largeSourceAccepted===1)document.title='Parser source OK';</script>"""
        elif self.path == "/parser-corp":
            body = f"<title>Parser CORP OK</title><script src='{peer}/corp.js'></script>"
        elif self.path == "/parser-coep":
            extra.append(("Cross-Origin-Embedder-Policy", "require-corp"))
            body = f"<title>Parser COEP OK</title><script src='{peer}/forbidden.js'></script>"
        elif self.path == "/parser-coep-grant":
            extra.append(("Cross-Origin-Embedder-Policy", "require-corp"))
            body = f"<title>Parser COEP pending</title><script src='{peer}/corp-cross.js'></script><script>if(remote!==7)throw Error('missing CORP script');document.title='Parser COEP grant OK';</script>"
        elif self.path == "/parser-credentialless-nocors":
            extra.append(("Cross-Origin-Embedder-Policy", "credentialless"))
            body = f"<title>Parser credentialless pending</title><script src='{peer}/asset.js'></script><script>if(remote!==7)throw Error('missing credentialless no-CORS script');document.title='Parser credentialless no-CORS OK';</script>"
        elif self.path == "/parser-credentialless-headerless":
            extra.append(("Cross-Origin-Embedder-Policy", "credentialless"))
            body = f"<title>Parser MIME pending</title><script src='{peer}/headerless.js'></script><script>if(typeof remote!=='undefined')throw Error('headerless opaque script ran');document.title='Parser credentialless MIME refusal OK';</script>"
        elif self.path == "/parser-credentialless-cors-grant":
            extra.append(("Cross-Origin-Embedder-Policy", "credentialless"))
            body = f"<title>Parser credentialless pending</title><script crossorigin=anonymous src='{peer}/cors-granted.js'></script><script>if(remote!==7)throw Error('missing credentialless CORS script');document.title='Parser credentialless CORS OK';</script>"
        elif self.path == "/parser-credentialless-cors-deny":
            extra.append(("Cross-Origin-Embedder-Policy", "credentialless"))
            body = f"<title>Parser credentialless CORS refusal OK</title><script crossorigin=anonymous src='{peer}/forbidden.js'></script>"
        elif self.path == "/parser-cors":
            body = f"<title>Parser CORS OK</title><script crossorigin=anonymous src='{peer}/forbidden.js'></script>"
        elif self.path == "/mixed":
            extra.append(("Set-Cookie", "owner=one; Secure; Path=/"))
            body = dynamic(peer.replace("https:", "http:") + "/forbidden.js", "Mixed content refusal OK", fail=True)
        elif self.path == "/leave.js":
            status = 302
            extra.append(("Location", peer + "/bounce.js"))
            body = ""
        elif self.path == "/bounce.js":
            status = 302
            extra.extend((("Location", peer + "/returned.js"), ("Set-Cookie", "thirdparty=bad; Secure; Path=/")))
            body = ""
        elif self.path in ("/corp.js", "/corp-site.js", "/corp-cross.js", "/corp-bounce.js"):
            mime = "text/javascript"
            extra.append(("Cross-Origin-Resource-Policy", "same-site" if self.path == "/corp-site.js" else "cross-origin" if self.path == "/corp-cross.js" else "same-origin"))
            body = "var remote=7;"
            if self.path == "/corp-bounce.js":
                status, body = 302, ""
                extra.append(("Location", peer + "/returned.js"))
        elif self.path == "/corp-duplicate.js":
            mime, body = "text/javascript", "var remote=7;"
            extra.extend((("Cross-Origin-Resource-Policy", "cross-origin"),
                          ("Cross-Origin-Resource-Policy", "cross-origin")))
        elif self.path == "/cors-granted.js":
            mime, body = "text/javascript", "var remote=7;"
            extra.append(("Access-Control-Allow-Origin", "*"))
        elif self.path == "/same.js":
            mime, body = "text/javascript", "var remote=7;"
        elif self.path in ("/asset.js", "/returned.js"):
            mime = "text/javascript"
            extra.append(("Set-Cookie", "thirdparty=bad; Secure; Path=/"))
            body = "var remote=7;"
        elif self.path == "/forbidden.js":
            mime, body = "text/javascript", "document.title='Forbidden script ran';"
        elif self.path == "/headerless.js":
            mime, body = None, "var remote=7;"
        elif self.path == "/not-js.js":
            body = "throw Error('MIME restriction failed');"
        elif self.path in ("/large.js", "/oversize.js"):
            mime = "text/javascript"
            length = LARGE_SOURCE_BYTES if self.path == "/large.js" else SOURCE_LIMIT + 1
            start = "var largeSourceStarted=1;/*"
            tail = "*/var largeSourceAccepted=1;"
            body = start + "x" * (length - len(start) - len(tail)) + tail
            extra.append(("Content-Encoding", "gzip"))
        elif self.path == "/downgrade.js":
            status = 302
            extra.append(("Location", peer.replace("https:", "http:") + "/forbidden.js"))
            body = ""
        else:
            status, body = 404, "Unexpected fixture request"
        data = body.encode()
        if ("Content-Encoding", "gzip") in extra:
            data = gzip.compress(data, compresslevel=1, mtime=0)
        self.send_response(status)
        if mime is not None:
            self.send_header("Content-Type", mime + "; charset=utf-8")
        for name, value in extra:
            self.send_header(name, value)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Connection", "close")
        self.end_headers()
        try:
            self.wfile.write(data)
        except (BrokenPipeError, ConnectionResetError, ssl.SSLError):
            pass
        self.close_connection = True


@contextmanager
def serving():
    first, other = Server(), Server()
    first.peer, other.peer = other, first
    workers = [threading.Thread(target=server.serve_forever, daemon=True) for server in (first, other)]
    for worker in workers:
        worker.start()
    try:
        yield first, other
    finally:
        for server in (first, other):
            server.shutdown()
            server.server_close()
        for worker in workers:
            worker.join(timeout=3)


def require(ok, message):
    if not ok:
        raise AssertionError(message)


def exercise(browser, folder, results, selected=None):
    with serving() as (first, other):
        def run(path, title, first_paths, other_paths, diagnostic=None, trust=None, succeeds=True):
            if selected is not None and path not in selected:
                return ""
            first.records.clear()
            other.records.clear()
            report = folder / (path.removeprefix("/") + ".txt")
            process = subprocess.run([str(browser), first.origin + path, "--trust-file",
                str(trust or FIXTURES / "ca.pem"), "--no-profile", "--activity-report", str(report),
                "--wait-ms", "5000" if path in ("/large", "/oversize") else "350"],
                capture_output=True, text=True, timeout=30)
            text = report.read_text(encoding="utf-8") if report.exists() else ""
            require((process.returncode == 0) == succeeds, f"{path}: {process.stderr}")
            require([entry["path"] for entry in first.records] == first_paths,
                    f"{path}: first-origin requests: {first.records}")
            require([entry["path"] for entry in other.records] == other_paths,
                    f"{path}: third-party requests: {other.records}")
            if title:
                require("Page title: " + title in text, f"{path}: missing title: {text}")
            require(all(not entry["cookie"] for entry in other.records), f"{path}: third-party cookie sent")
            if diagnostic:
                require(diagnostic in text, f"{path}: missing diagnostic {diagnostic!r}: {text[-4000:]}")
            results["checks"].append({"case": path, "passed": True, "requests": first_paths + other_paths,
                                      "report_sha256": hashlib.sha256(text.encode()).hexdigest()})
            return text

        run("/parser", "Parser cross-origin OK", ["/parser"], ["/asset.js"])
        run("/dynamic", "Dynamic cross-origin OK", ["/dynamic"], ["/asset.js"])
        run("/redirect", "Redirect credentials OK", ["/redirect", "/leave.js", "/returned.js"], ["/bounce.js"])
        if selected is None or "/redirect" in selected:
            require(first.records[1]["cookie"] == "owner=one", "Same-origin starting hop lost its cookie")
            require(first.records[2]["cookie"] == "", "Redirect back restored credentials")
        run("/csp-direct", "CSP refusal OK", ["/csp-direct"], [], "Content Security Policy")
        run("/csp-redirect", "CSP refusal OK", ["/csp-redirect", "/leave.js"], [], "Content Security Policy")
        run("/parser-csp-redirect", "Parser CSP redirect OK", ["/parser-csp-redirect", "/leave.js"], [], "Content Security Policy")
        run("/cors", "CORS refusal OK", ["/cors"], ["/asset.js"], "CORS response is missing Access-Control-Allow-Origin.")
        run("/parser-cors", "Parser CORS OK", ["/parser-cors"], ["/forbidden.js"], "CORS response is missing Access-Control-Allow-Origin.")
        run("/integrity", "Integrity refusal OK", ["/integrity"], ["/asset.js"], "Subresource Integrity")
        run("/mixed", "Mixed content refusal OK", ["/mixed"], [], "mixed content")
        run("/mime", "MIME refusal OK", ["/mime"], ["/not-js.js"], "JavaScript Content-Type")
        run("/large", "Large script OK", ["/large"], ["/large.js"])
        run("/parser-large", "Parser source OK", ["/parser-large"], ["/large.js"])
        run("/oversize", "Source limit OK", ["/oversize"], ["/oversize.js"], "Decompressed data exceeds its output limit")
        run("/corp", "CORP refusal OK", ["/corp"], ["/corp.js"], "Cross-Origin-Resource-Policy")
        run("/corp-site-allow", "CORP same-site OK", ["/corp-site-allow"], ["/corp-site.js"])
        run("/corp-site-deny", "CORP site refusal OK", ["/corp-site-deny"], ["/corp-site.js"], "Cross-Origin-Resource-Policy same-site blocked")
        run("/corp-cross", "CORP cross-origin OK", ["/corp-cross"], ["/corp-cross.js"])
        run("/corp-redirect", "CORP redirect refusal OK", ["/corp-redirect"], ["/corp-bounce.js"], "Cross-Origin-Resource-Policy")
        run("/parser-corp", "Parser CORP OK", ["/parser-corp"], ["/corp.js"], "Cross-Origin-Resource-Policy")
        run("/coep-corp-cross", "COEP CORP cross-origin OK", ["/coep-corp-cross"], ["/corp-cross.js"])
        run("/coep-cors-grant", "COEP CORS cross-origin OK", ["/coep-cors-grant"], ["/cors-granted.js"])
        run("/coep-cors-deny", "COEP CORS refusal OK", ["/coep-cors-deny"], ["/asset.js"], "CORS")
        run("/coep-corp-redirect", "COEP redirect refusal OK", ["/coep-corp-redirect", "/leave.js"], ["/bounce.js"], "Cross-Origin-Embedder-Policy")
        run("/coep-duplicate", "COEP duplicate refusal OK", ["/coep-duplicate"], ["/corp-duplicate.js"], "Cross-Origin-Resource-Policy")
        run("/coep", "COEP refusal OK", ["/coep"], ["/asset.js"], "Cross-Origin-Embedder-Policy")
        run("/coep-credentialless", "Credentialless no-CORS cross-origin OK", ["/coep-credentialless"], ["/asset.js"])
        run("/coep-credentialless-mime", "Credentialless MIME refusal OK", ["/coep-credentialless-mime"], ["/not-js.js"], "JavaScript Content-Type")
        run("/parser-credentialless-nocors", "Parser credentialless no-CORS OK", ["/parser-credentialless-nocors"], ["/asset.js"])
        run("/parser-credentialless-headerless", "Parser credentialless MIME refusal OK", ["/parser-credentialless-headerless"], ["/headerless.js"], "JavaScript Content-Type")
        run("/coep-credentialless-cors-grant", "Credentialless CORS cross-origin OK", ["/coep-credentialless-cors-grant"], ["/cors-granted.js"])
        run("/coep-credentialless-cors-deny", "Credentialless CORS refusal OK", ["/coep-credentialless-cors-deny"], ["/asset.js"], "CORS response is missing Access-Control-Allow-Origin.")
        run("/parser-credentialless-cors-grant", "Parser credentialless CORS OK", ["/parser-credentialless-cors-grant"], ["/cors-granted.js"])
        run("/parser-credentialless-cors-deny", "Parser credentialless CORS refusal OK", ["/parser-credentialless-cors-deny"], ["/forbidden.js"], "CORS response is missing Access-Control-Allow-Origin.")
        run("/coep-same", "COEP same-origin OK", ["/coep-same", "/same.js"], [])
        run("/coep-report", "COEP report-only OK", ["/coep-report"], ["/asset.js"])
        run("/parser-coep", "Parser COEP OK", ["/parser-coep"], ["/forbidden.js"], "Cross-Origin-Embedder-Policy")
        run("/parser-coep-grant", "Parser COEP grant OK", ["/parser-coep-grant"], ["/corp-cross.js"])
        run("/redirect-downgrade", "Downgrade redirect refusal OK", ["/redirect-downgrade"], ["/downgrade.js"], "unencrypted HTTP")
        # The same servers remain unreachable with a different bundled test root.
        run("/untrusted", None, [], [], trust=FIXTURES / "ec-ca.pem", succeeds=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--browser", type=Path, required=True)
    parser.add_argument("--case", action="append", help="Run selected exact fixture routes; default all")
    parser.add_argument("--output", type=Path)
    options = parser.parse_args()
    browser = options.browser.resolve()
    result = {"tool": Path(__file__).name, "browser_sha256": hashlib.sha256(browser.read_bytes()).hexdigest(),
              "checks": [], "passed": False, "scope": "Original loopback TLS fixtures; no live Google validation"}
    try:
        with tempfile.TemporaryDirectory(prefix="chezcat-script-policy-") as directory:
            exercise(browser, Path(directory), result, options.case)
        result["passed"] = True
    except (AssertionError, OSError, subprocess.SubprocessError) as error:
        result["error"] = str(error)
    if options.output:
        options.output.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result, indent=2))
    raise SystemExit(0 if result["passed"] else 1)


if __name__ == "__main__":
    main()
