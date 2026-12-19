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
            script_case=case.startswith('script-')
            variant=case.removeprefix('script-').split('-',1)[-1] if script_case else case
            insecure=f'http://localhost:{self.server.server_port}/form-result'
            plain=f'http://127.0.0.1:{self.server.plain_port}/form-result'
            action=plain if variant in ('plain','no-directive') else insecure.replace('/form-result','/form-redirect' if variant=='redirect' else '/form-result')
            policy=("upgrade-insecure-requests; form-action 'none'" if variant=='deny' else
                    "form-action *" if variant=='no-directive' else
                    "upgrade-insecure-requests; form-action *" if variant=='plain' else
                    "upgrade-insecure-requests; form-action 'self'")
            markup=f"<!doctype html><title>FORM_{case}</title><form method=post action='{action}'><input name=secret value=canary><input id=submit name=submit type=submit value=Send></form>"
            if script_case:
                method="requestSubmit" if case.startswith("script-request-") else "submit"
                markup=f"<!doctype html><title>FORM_{case}</title><form id=f method=post action='{action}'><input name=secret value=canary></form><script>document.title='SCRIPT_ENTERED';try{{document.getElementById('f').{method}();document.title='SCRIPT_QUEUED';}}catch(e){{document.title='SCRIPT_ERROR '+e.message;}}</script>"
            if variant=='meta':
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
    parser.add_argument('--phase',choices=('baseline','candidate','script-baseline','script-candidate'),required=True)
    args=parser.parse_args()
    exe=args.browser.resolve()
    secure=TlsFixtureServer(('127.0.0.1',0),Secure,context(FIXTURES/'server-chain.pem',FIXTURES/'server-key.pem'))
    plain=http.server.ThreadingHTTPServer(('127.0.0.1',0),Plain)
    secure.requests=[];plain.requests=[];secure.plain_port=plain.server_port
    with serving(secure),serving(plain),tempfile.TemporaryDirectory(prefix='chezcat-form-probe-') as tmp:
        d=pathlib.Path(tmp)
        cases=('script-submit-header','script-request-header','script-submit-meta','script-request-redirect','script-submit-plain','script-submit-no-directive','script-request-deny') if args.phase.startswith('script-') else ('header','meta','redirect','nojs','plain','no-directive','deny')
        for case in cases:
            variant=case.removeprefix('script-').split('-',1)[-1] if case.startswith('script-') else case
            before=len(secure.requests);plain_before=len(plain.requests)
            script=d/f'{case}.tsv';script.write_text('wait\t1800\nsnapshot\tresult\n' if args.phase.startswith('script-') else 'wait\t300\nsnapshot\tloaded\nclick\tsubmit\nwait\t1500\nsnapshot\tresult\n',encoding='utf-8')
            out=d/case
            command=[str(exe),f'https://localhost:{secure.server_port}/page-form-{case}','--trust-file',str(FIXTURES/'ca.pem'),'--dev-input-script',str(script),'--dev-input-output',str(out),'--no-javascript' if case=='nojs' else '--javascript','--no-profile']
            run=subprocess.run(command,capture_output=True,text=True,timeout=45)
            tls=secure.requests[before:]; clear=plain.requests[plain_before:]
            assert clear==[],(case,'plaintext contact',clear)
            assert tls[0]==('GET','/page-form-'+case,b''),(case,tls)
            success=(args.phase=='candidate' and case in ('header','meta','redirect','nojs')) or (args.phase=='script-candidate' and case in ('script-submit-header','script-request-header','script-submit-meta','script-request-redirect'))
            body=b'secret=canary' if args.phase.startswith('script-') else b'secret=canary&submit=Send'
            expected=[('POST','/form-redirect',body),('POST','/form-result',body)] if variant=='redirect' else [('POST','/form-result',body)]
            assert tls[1:]==(expected if success else []),(case,tls,run.stderr[-500:])
            if not args.phase.startswith('script-'): assert (run.returncode==0)==success,(case,run.returncode,run.stderr[-500:])
            if not args.phase.startswith('script-') and variant=='no-directive': assert 'HTTPS form submission to unencrypted HTTP was blocked.' in run.stderr
            if variant=='deny' and args.phase=='candidate': assert 'form-action blocked' in run.stderr
            if args.phase.startswith('script-'):
                activity=(out/'final.activity.txt').read_text()
                error=next((line for line in activity.splitlines() if 'JavaScript error at' in line),'')
                title=next((line for line in activity.splitlines() if line.startswith('Page title: ')),'')
                if args.phase=='script-baseline':
                    assert title=='Page title: SCRIPT_ENTERED' and 'HTTPS form submission to unencrypted HTTP was blocked.' in error,(case,title,error)
                elif success:
                    assert title=='Page title: SECURE_FORM_RESULT' and not error,(case,title,error)
                else:
                    assert title=='Page title: SCRIPT_ENTERED' and error,(case,title,error)
                print(case,'PASS','exit',run.returncode,'title',title,'scriptError',error,'tls',tls,'plain',clear)
            else: print(case,'PASS','exit',run.returncode,'tls',tls,'plain',clear)
if __name__=='__main__': main()