#!/usr/bin/env python3
"""Real-browser loopback CSP upgrade-insecure-requests regression."""
from __future__ import annotations
import argparse
import http.server
import re
from contextlib import contextmanager
from pathlib import Path
import subprocess
import tempfile
import threading
from https_fixture_server import FIXTURES, TlsFixtureHandler, TlsFixtureServer, context

ASSETS = ('/script.js', '/sheet.css', '/pixel.ppm')
FONT = (Path(__file__).resolve().parents[1] / 'pages/fonts/chezcat-geometry.ttf').read_bytes()
MEDIA = (Path(__file__).resolve().parents[1] / 'tools/fixtures/scene-intra.ivf').read_bytes()

class PlainHandler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.server.requests.append(self.path)
        body = b'PLAIN_RESPONSE'
        self.send_response(200)
        self.send_header('Content-Type', 'text/plain')
        self.send_header('Access-Control-Allow-Origin', self.headers.get('Origin', '*'))
        self.send_header('Content-Length', str(len(body)))
        self.send_header('Connection', 'close')
        self.end_headers()
        self.wfile.write(body)
        self.close_connection = True

    def log_message(self, fmt, *args):
        pass


class Handler(TlsFixtureHandler):
    def log_message(self, fmt, *args):
        pass

    def route(self, send_body):
        path = self.path.split('?', 1)[0]
        self.server.requests.append(path)
        port = self.server.server_address[1]
        prefix = f'http://localhost:{port}'
        if path.startswith('/page-connect-'):
            plain = f'http://127.0.0.1:{self.server.plain_port}'
            source = plain if path in ('/page-connect-no', '/page-connect-malformed') else prefix
            entry = 'connect-redirect' if path == '/page-connect-redirect' else 'connect-data'
            url = f'{source}/{entry}'
            if path == '/page-connect-xhr' or path in ('/page-connect-no', '/page-connect-malformed'):
                code = (f"var r=new XMLHttpRequest();r.open('GET','{url}');"
                        "r.onload=function(){document.title='XHR_'+r.responseText};r.send();")
            else:
                code = (f"fetch('{url}').then(function(r){{return r.text()}})"
                        ".then(function(t){document.title='FETCH_'+t});")
            markup = '<!doctype html><title>Connect upgrade probe</title><script>' + code + '</script>'
            policy = "upgrade-insecure-requests; connect-src 'self'; script-src 'unsafe-inline'"
            if path == '/page-connect-meta':
                markup = markup.replace('<script>', f'<meta http-equiv="Content-Security-Policy" content="{policy}"><script>', 1)
                headers = ()
            else:
                if path == '/page-connect-no':
                    policy = "connect-src *; script-src 'unsafe-inline'"
                elif path == '/page-connect-malformed':
                    policy = "upgrade-insecure-requests invalid; connect-src *; script-src 'unsafe-inline'"
                elif path == '/page-connect-deny':
                    policy = "upgrade-insecure-requests; connect-src 'none'; script-src 'unsafe-inline'"
                headers = (('Content-Security-Policy', policy),)
            self.reply(markup.encode(), send_body, extra=headers)
        elif path.startswith('/page-media-'):
            source = 'redirect.ivf' if path == '/page-media-redirect' else 'clip.ivf'
            mode = (' crossorigin="anonymous"' if path == '/page-media-cors' else
                    ' crossorigin="use-credentials"' if path == '/page-media-credentials' else '')
            markup = (f'<!doctype html><title>Media upgrade probe</title>'
                      f'<video id=movie src="{prefix}/{source}"{mode} controls width=64 height=48></video>')
            headers = ()
            if path in ('/page-media-header', '/page-media-redirect', '/page-media-cors', '/page-media-credentials'):
                headers = (('Content-Security-Policy', "upgrade-insecure-requests; media-src 'self'"),)
            elif path == '/page-media-meta':
                markup = markup.replace('<video', """<meta http-equiv="Content-Security-Policy" content="upgrade-insecure-requests; media-src 'self'"><video""", 1)
            elif path == '/page-media-deny':
                headers = (('Content-Security-Policy', "upgrade-insecure-requests; media-src 'none'"),)
            elif path == '/page-media-no':
                headers = (('Content-Security-Policy', "media-src 'self'"),)
            elif path == '/page-media-malformed':
                headers = (('Content-Security-Policy', "upgrade-insecure-requests invalid; media-src 'self'"),)
            self.reply(markup.encode(), send_body, extra=headers)
        elif path.startswith('/page-font-'):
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
        elif path == '/connect-data':
            self.reply(b'SECURE_RESPONSE', send_body, content_type='text/plain')
        elif path == '/connect-redirect':
            self.redirect(f'{prefix}/connect-data', send_body)
        elif path == '/clip.ivf':
            self.reply(MEDIA, send_body, content_type='video/x-ivf',
                extra=(('Access-Control-Allow-Origin', f'https://localhost:{port}'),
                       ('Access-Control-Allow-Credentials', 'true')))
        elif path == '/redirect.ivf':
            self.redirect(f'{prefix}/clip.ivf', send_body)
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
    scope = parser.add_mutually_exclusive_group()
    scope.add_argument('--font-only', action='store_true')
    scope.add_argument('--media-only', action='store_true')
    scope.add_argument('--connect-only', action='store_true')
    args = parser.parse_args()
    browser = args.browser.resolve()
    server = TlsFixtureServer(('127.0.0.1', 0), Handler,
        context(FIXTURES / 'server-chain.pem', FIXTURES / 'server-key.pem'))
    server.requests = []
    plain = http.server.ThreadingHTTPServer(('127.0.0.1', 0), PlainHandler)
    plain.daemon_threads = False
    plain.block_on_close = True
    plain.requests = []
    server.plain_port = plain.server_address[1]
    results = {}
    with serving(server), serving(plain), tempfile.TemporaryDirectory(prefix='chezcat-csp-upgrade-') as temp:
        if args.connect_only:
            pages = ('connect-fetch', 'connect-xhr', 'connect-meta',
                     'connect-redirect', 'connect-no', 'connect-deny', 'connect-malformed')
        elif args.media_only:
            pages = ('media-header', 'media-meta', 'media-redirect', 'media-cors',
                     'media-credentials', 'media-no', 'media-deny', 'media-malformed')
        elif args.font_only:
            pages = ('font-header', 'font-meta', 'font-redirect',
                     'font-no', 'font-deny', 'font-malformed')
        else:
            pages = ('header', 'meta', 'meta-late', 'dynamic',
                     'redirect', 'no', 'deny', 'malformed')
        for page in pages:
            before = len(server.requests)
            plain_before = len(plain.requests)
            output = Path(temp) / f'{page}.ppm'
            activity = Path(temp) / f'{page}.txt'
            url = f'https://localhost:{server.server_address[1]}/page-{page}'
            process = subprocess.run([str(browser), '--trust-file', str(FIXTURES / 'ca.pem'),
                url, '--render', str(output), '--activity-report', str(activity), '--wait-ms', '8000' if args.connect_only else '600'],
                capture_output=True, text=True, timeout=45)
            assert process.returncode == 0 and output.is_file(), (page, process.stderr)
            observed = server.requests[before:]
            assets = [part for part in observed if part != '/page-' + page]
            plain_observed = plain.requests[plain_before:]
            if args.connect_only:
                expected = args.phase == 'candidate' and page in (
                    'connect-fetch', 'connect-xhr', 'connect-meta', 'connect-redirect')
                expect = (['/connect-redirect', '/connect-data'] if page == 'connect-redirect'
                          else ['/connect-data']) if expected else []
                expected_plain = []
                assert plain_observed == expected_plain, (page, plain_observed, expected_plain)
            elif args.media_only:
                expected_media = args.phase == 'candidate' and page in (
                    'media-header', 'media-meta', 'media-redirect', 'media-cors', 'media-credentials')
                expect = (['/redirect.ivf', '/clip.ivf'] if page == 'media-redirect'
                          else ['/clip.ivf']) if expected_media else []
            elif args.font_only:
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
            assert sorted(assets) == sorted(expect), (page, observed, expect, [line for line in report.splitlines() if any(word in line.lower() for word in ('fetch', 'xhr', 'script request', 'connect-src', 'blocked', 'error(s)', 'request failed'))][-30:])
            if args.connect_only and args.phase == 'candidate' and page in ('connect-fetch', 'connect-xhr', 'connect-meta', 'connect-redirect'):
                title = 'XHR_SECURE_RESPONSE' if page == 'connect-xhr' else 'FETCH_SECURE_RESPONSE'
                assert f'Page title: {title}' in report, (page, 'script response was not delivered', report[-2000:])
            if args.media_only and args.phase == 'candidate' and page in ('media-header', 'media-meta', 'media-redirect', 'media-cors', 'media-credentials'):
                assert re.search(
                    r'HTML video binding node=\d+ ready_state=4 network_state=1 width=64 height=48',
                    report), (page, 'media did not decode', report[-2000:])
            if args.font_only and args.phase == 'candidate' and page in ('font-header', 'font-meta', 'font-redirect'):
                assert re.search(r'FONTS: [1-9][0-9]* page face\(s\), [1-9][0-9]* source bytes', report), (page, 'font did not decode', report[-2000:])
            if args.phase == 'candidate' and page in ('header', 'meta', 'meta-late', 'dynamic', 'redirect'):
                assert re.search(r'\bdom_commit=[1-9][0-9]*\b', report), (page, 'no DOM commit', report[-1600:])
            results[page] = {'tls': observed, 'plain': plain_observed} if args.connect_only else observed
    print('PASS', args.phase, results)

if __name__ == '__main__':
    main()
