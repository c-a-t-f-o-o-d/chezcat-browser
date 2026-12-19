from __future__ import annotations
import argparse, http.server, pathlib, subprocess, sys, tempfile, threading
from contextlib import contextmanager
ROOT=pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'tools'))
from https_fixture_server import TlsFixtureHandler,TlsFixtureServer,FIXTURES,context
class Secure(TlsFixtureHandler):
    def log_message(self,*args): pass
    def route(self,send_body):
        path=self.path.split('?',1)[0]
        self.server.requests.append(('GET',path,b''))
        if path.startswith('/page-form-'):
            case=path.removeprefix('/page-form-')
            insecure=f'http://localhost:{self.server.server_port}/form-result'
            plain=f'http://127.0.0.1:{self.server.plain_port}/form-result'
            action=plain if case in ('plain','no-directive') else insecure.replace('/form-result','/form-redirect' if case=='redirect' else '/form-result')
            policy=("upgrade-insecure-requests; form-action 'none'" if case=='deny' else
                    "form-action *" if case=='no-directive' else
                    "upgrade-insecure-requests; form-action *" if case=='plain' else
                    "upgrade-insecure-requests; form-action 'self'")
            markup=f"<!doctype html><title>FORM_{case}</title><form method=post action='{action}'><input name=secret value=canary><input id=submit name=submit type=submit value=Send></form>"
            if case=='meta':
                markup=markup.replace('<form',f'<meta http-equiv="Content-Security-Policy" content="{policy}"><form',1)
                headers=()
            else: headers=(('Content-Security-Policy',policy),)
            self.reply(markup.encode(),send_body,extra=headers)
        elif path=='/form-result':
            self.reply(b'<!doctype html><title>SECURE_FORM_RESULT</title>',send_body)
        else: super().route(send_body)
    def do_POST(self):
        length=int(self.headers.get('Content-Length','0'))
        if not 0<=length<=4096: raise ValueError('probe body limit')
        body=self.rfile.read(length)
        self.server.requests.append(('POST',self.path,body))
        if self.path=='/form-redirect':
            self.reply(b'',True,307,extra=(('Location',f'http://localhost:{self.server.server_port}/form-result'),))
        else:
            self.reply(b'<!doctype html><title>SECURE_FORM_RESULT</title>',True)
class Plain(http.server.BaseHTTPRequestHandler):
    def log_message(self,*args): pass
    def do_POST(self):
        length=int(self.headers.get('Content-Length','0'))
        if not 0<=length<=4096: raise ValueError('probe body limit')
        body=self.rfile.read(length)
        self.server.requests.append(('POST',self.path,body))
        data=b'<!doctype html><title>PLAIN_FORM_RESULT</title>'
        self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(data)));self.send_header('Connection','close');self.end_headers();self.wfile.write(data);self.close_connection=True
@contextmanager
def serving(server):
    thread=threading.Thread(target=server.serve_forever,kwargs={'poll_interval':0.05},daemon=True)
    thread.start()
    try: yield
    finally: server.shutdown();server.server_close();thread.join(timeout=3)
def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--browser',type=pathlib.Path,required=True)
    parser.add_argument('--phase',choices=('baseline','candidate'),required=True)
    args=parser.parse_args()
    exe=args.browser.resolve()
    secure=TlsFixtureServer(('127.0.0.1',0),Secure,context(FIXTURES/'server-chain.pem',FIXTURES/'server-key.pem'))
    plain=http.server.ThreadingHTTPServer(('127.0.0.1',0),Plain)
    secure.requests=[];plain.requests=[];secure.plain_port=plain.server_port
    with serving(secure),serving(plain),tempfile.TemporaryDirectory(prefix='chezcat-form-probe-') as tmp:
        d=pathlib.Path(tmp)
        for case in ('header','meta','redirect','nojs','plain','no-directive','deny'):
            before=len(secure.requests);plain_before=len(plain.requests)
            script=d/f'{case}.tsv';script.write_text('wait\t300\nsnapshot\tloaded\nclick\tsubmit\nwait\t1500\nsnapshot\tresult\n',encoding='utf-8')
            out=d/case
            command=[str(exe),f'https://localhost:{secure.server_port}/page-form-{case}','--trust-file',str(FIXTURES/'ca.pem'),'--dev-input-script',str(script),'--dev-input-output',str(out),'--no-javascript' if case=='nojs' else '--javascript','--no-profile']
            run=subprocess.run(command,capture_output=True,text=True,timeout=45)
            tls=secure.requests[before:]; clear=plain.requests[plain_before:]
            assert clear==[],(case,'plaintext contact',clear)
            assert tls[0]==('GET','/page-form-'+case,b''),(case,tls)
            success=args.phase=='candidate' and case in ('header','meta','redirect','nojs')
            expected=[('POST','/form-redirect',b'secret=canary&submit=Send'),('POST','/form-result',b'secret=canary&submit=Send')] if case=='redirect' else [('POST','/form-result',b'secret=canary&submit=Send')]
            assert tls[1:]==(expected if success else []),(case,tls,run.stderr[-500:])
            assert (run.returncode==0)==success,(case,run.returncode,run.stderr[-500:])
            if case=='no-directive': assert 'HTTPS form submission to unencrypted HTTP was blocked.' in run.stderr
            if case=='deny' and args.phase=='candidate': assert 'form-action blocked' in run.stderr
            print(case,'PASS','tls',tls,'plain',clear)
if __name__=='__main__': main()