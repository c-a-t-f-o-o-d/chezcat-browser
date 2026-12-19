#!/usr/bin/env python3
"""Real-browser loopback CSP upgrade-insecure-requests regression."""
from __future__ import annotations
import argparse
import re
from contextlib import contextmanager
from pathlib import Path
import subprocess
import tempfile
import threading
from https_fixture_server import FIXTURES, TlsFixtureHandler, TlsFixtureServer, context

ASSETS = ('/script.js', '/sheet.css', '/pixel.ppm')
FONT = (Path(__file__).resolve().parents[1] / 'pages/fonts/chezcat-geometry.ttf').read_bytes()

class Handler(TlsFixtureHandler):
    def log_message(self, fmt, *args):
        pass

    def route(self, send_body):
        path = self.path.split('?', 1)[0]
        self.server.requests.append(path)
        port = self.server.server_address[1]
        prefix = f'http://localhost:{port}'
        if path.startswith('/page-font-'):
            source = 'redirect.ttf' if path == '/page-font-redirect' else 'face.ttf'
            markup = (f"<!doctype html><title>Font upgrade probe</title>"
                      f"<style>@font-face{{font-family:Probe;src:url('{prefix}/{source}') format(truetype)}}"
                      "p{font-family:Probe}</style><p id=mark>AV</p>")
            headers = ()
            if path in ('/page-font-header', '/page-font-redirect'):
                headers = (('Content-Security-Policy', "upgrade-insecure-requests; font-src 'self'; style-src 'unsafe-inline'"),)
            elif path == '/page-font-meta':
                markup = markup.replace('<style>', '<meta http-equiv="Content-Security-Policy" content="upgrade-insecure-requests; font-src \'self\'; style-src \'unsafe-inline\'"><style>', 1)
            elif path == '/page-font-deny':
                headers = (('Content-Security-Policy', "upgrade-insecure-requests; font-src 'none'; style-src 'unsafe-inline'"),)
            elif path == '/page-font-no':
                headers = (('Content-Security-Policy', "font-src 'self'; style-src 'unsafe-inline'"),)
            elif path == '/page-font-malformed':
                headers = (('Content-Security-Policy', "upgrade-insecure-requests ignored-value; font-src 'self'; style-src 'unsafe-inline'"),)
            self.reply(markup.encode(), send_body, extra=headers)
        elif path.startswith('/page-'):
            markup = ("<!doctype html><title>CSP upgrade probe</title>"
                      f"<script src='{prefix}/script.js'></script>"
                      f"<link rel='stylesheet' href='{prefix}/sheet.css'>"
                      f"<img src='{prefix}/pixel.ppm'>"
                      "<p id=mark>Visible secure resource probe</p>")
            headers = ()
            if path == '/page-header':
                headers = (('Content-Security-Policy', "upgrade-insecure-requests; script-src 'self'; style-src 'self'; img-src 'self'"),)
            elif path == '/page-deny':
                headers = (('Content-Security-Policy', "upgrade-insecure-requests; default-src 'none'"),)
            elif path == '/page-meta':
                markup = markup.replace('<script', '<meta http-equiv="Content-Security-Policy" content="upgrade-insecure-requests; script-src \'self\'; style-src \'self\'; img-src \'self\'"><script', 1)
            elif path == '/page-meta-late':
                markup = (f"<!doctype html><script src='{prefix}/early.js'></script>"
                          "<meta http-equiv=Content-Security-Policy content='upgrade-insecure-requests; script-src https:'>"
                          f"<script src='{prefix}/late.js'></script>")
            elif path == '/page-malformed':
                headers = (('Content-Security-Policy', "upgrade-insecure-requests ignored-value; script-src 'self'; style-src 'self'; img-src 'self'"),)
            elif path == '/page-redirect':
                markup = f"<!doctype html><script src='{prefix}/redirect.js'></script>"
                headers = (('Content-Security-Policy', "upgrade-insecure-requests; script-src 'self'"),)
            elif path == '/page-dynamic':
                markup = ("<!doctype html><title>Dynamic upgrade probe</title><p id=mark>Dynamic resource probe</p>"
                          "<script>var p='" + prefix + "';"
                          "var s=document.createElement('script');s.src=p+'/script.js';document.head.appendChild(s);"
                          "var l=document.createElement('link');l.rel='stylesheet';l.href=p+'/sheet.css';document.head.appendChild(l);"
                          "var i=document.createElement('img');i.src=p+'/pixel.ppm';document.body.appendChild(i);</script>")
                headers = (('Content-Security-Policy', "upgrade-insecure-requests; script-src 'self' 'unsafe-inline'; style-src 'self'; img-src 'self'"),)
            self.reply(markup.encode(), send_body, extra=headers)
        elif path in ('/script.js', '/early.js', '/late.js'):
            self.reply(b"document.title='UPGRADED_SCRIPT';", send_body, content_type='text/javascript')
        elif path == '/sheet.css':
            self.reply(b'#mark{background:#3269cc;color:white}', send_body, content_type='text/css')
        elif path == '/pixel.ppm':
            self.reply(b'P6\n1 1\n255\n\x00\x00\xff', send_body, content_type='image/x-portable-pixmap')
        elif path == '/face.ttf':
            self.reply(FONT, send_body, content_type='font/ttf')
        elif path == '/redirect.ttf':
            self.redirect(f'{prefix}/face.ttf', send_body)
        elif path == '/redirect.js':
            self.redirect(f'{prefix}/secret.js', send_body)
        elif path == '/secret.js':
            self.reply(b"document.title='UPGRADED_REDIRECT';", send_body, content_type='text/javascript')
        else:
            super().route(send_body)

@contextmanager
def serving(server):
    worker = threading.Thread(target=server.serve_forever, kwargs={'poll_interval': 0.05}, daemon=True)
    worker.start()
    try:
        yield server
    finally:
        server.shutdown(); server.server_close(); worker.join(timeout=3)

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--browser', type=Path, required=True)
    parser.add_argument('--phase', choices=('baseline', 'candidate'), required=True)
    parser.add_argument('--font-only', action='store_true')
    args = parser.parse_args()
    browser = args.browser.resolve()
    server = TlsFixtureServer(('127.0.0.1', 0), Handler,
        context(FIXTURES / 'server-chain.pem', FIXTURES / 'server-key.pem'))
    server.requests = []
    results = {}
    with serving(server), tempfile.TemporaryDirectory(prefix='chezcat-csp-upgrade-') as temp:
        pages = ('font-header', 'font-meta', 'font-redirect', 'font-no', 'font-deny', 'font-malformed') if args.font_only else ('header', 'meta', 'meta-late', 'dynamic', 'redirect', 'no', 'deny', 'malformed')
        for page in pages:
            before = len(server.requests)
            output = Path(temp) / f'{page}.ppm'
            activity = Path(temp) / f'{page}.txt'
            url = f'https://localhost:{server.server_address[1]}/page-{page}'
            process = subprocess.run([str(browser), '--trust-file', str(FIXTURES / 'ca.pem'),
                url, '--render', str(output), '--activity-report', str(activity), '--wait-ms', '600'],
                capture_output=True, text=True, timeout=45)
            assert process.returncode == 0 and output.is_file(), (page, process.stderr)
            observed = server.requests[before:]
            assets = [part for part in observed if part != '/page-' + page]
            if args.font_only:
                expect = (['/redirect.ttf', '/face.ttf'] if page == 'font-redirect' else ['/face.ttf']) if args.phase == 'candidate' and page in ('font-header', 'font-meta', 'font-redirect') else []
            elif args.phase == 'candidate' and page in ('header', 'meta', 'dynamic'):
                expect = list(ASSETS)
            elif args.phase == 'candidate' and page == 'meta-late':
                expect = ['/late.js']
            elif args.phase == 'candidate' and page == 'redirect':
                expect = ['/redirect.js', '/secret.js']
            else:
                expect = []
            report = activity.read_text()
            assert sorted(assets) == sorted(expect), (page, observed, expect, report[-1600:])
            if args.font_only and args.phase == 'candidate' and page in ('font-header', 'font-meta', 'font-redirect'):
                assert re.search(r'FONTS: [1-9][0-9]* page face\(s\), [1-9][0-9]* source bytes', report), (page, 'font did not decode', report[-2000:])
            if args.phase == 'candidate' and page in ('header', 'meta', 'meta-late', 'dynamic', 'redirect'):
                assert re.search(r'\bdom_commit=[1-9][0-9]*\b', report), (page, 'no DOM commit', report[-1600:])
            results[page] = observed
    print('PASS', args.phase, results)

if __name__ == '__main__':
    main()
