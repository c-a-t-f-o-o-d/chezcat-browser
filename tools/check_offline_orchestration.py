"""Controlled offline phase/resume checks; no browser, Rust or network execution."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

import verify_offline as verification

TOOLS=Path(__file__).resolve().parent
DRIVER=r'''
import json,os,sys,threading
from pathlib import Path
sys.path.insert(0,sys.argv[1])
import verify_offline as v
v.ROOT=Path(sys.argv[2])
lock=threading.Lock()
real_output=v.subprocess.check_output
def output(command,**kwargs):
    if command[:4]==['rustup','run','1.99.1','rustc']:return 'Controlled compiler fixture; no native compilation'
    return real_output(command,**kwargs)
v.subprocess.check_output=output
def execute(command,log,root,timeout):
    label=log.stem
    with lock:
        with (root/'results/commands.jsonl').open('a',encoding='utf-8') as stream:
            stream.write(json.dumps({'label':label,'command':command,'timeout':timeout})+'\n')
    mode=os.environ.get('OFFLINE_FIXTURE_MODE','')
    if label=='release':(root/'ChezCat.exe').write_bytes(b'Controlled fixture bytes; not a native executable')
    text='Controlled command: '+label+'\n'
    if label.startswith('journey-'):
        evidence=log.parent/'controlled-journeys'/label
        if mode=='duplicate-journey' and label=='journey-1':
            evidence=log.parent/'controlled-journeys'/'journey-0'
        else:
            evidence.mkdir(parents=True)
            source=v.capture_tests.source_identity(root)
            manifest={'source_before':source,'source_after':source,
                      'executable_sha256':v.capture_tests.sha256(root/'ChezCat.exe'),
                      'checks':{'controlled_behavior':True}}
            if label=='journey-0':
                if mode=='bad-source':manifest['source_before']={}
                if mode=='bad-exe':manifest['executable_sha256']='0'*64
                if mode=='empty-checks':manifest['checks']={}
                if mode=='failed-check':manifest['checks']['controlled_behavior']=False
            v.capture_tests.write_json(evidence/'manifest.json',manifest)
        text+='Evidence: '+str(evidence)+'\n'
    log.write_text(text,encoding='utf-8')
    failed=mode=='normal-failure' and label=='normal'
    return {'state':'failed' if failed else 'completed','exit_code':1 if failed else 0,
            'started_utc':v.capture_tests.now(),'finished_utc':v.capture_tests.now(),
            'log':log.name,'sha256':v.capture_tests.sha256(log)}
v.capture_tests.execute=execute
arguments=sys.argv[3:]
if arguments==['all']:
    sys.argv=['unrelated-caller','--unrelated-option']
    raise SystemExit(v.main())
raise SystemExit(v.main(arguments))
'''

class Controls(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory(prefix='chezcat-offline-phase-controls-')
        self.addCleanup(self.temp.cleanup)
        self.base=Path(self.temp.name)
        self.driver=self.base/'controlled-driver.py';self.driver.write_text(DRIVER,encoding='utf-8')
        self.env=dict(os.environ)
        for name in (*verification.OVERRIDES,'CHEZCAT_VERIFICATION_ROOT','CARGO_TARGET_DIR',
                     'GIT_DIR','GIT_WORK_TREE','GIT_INDEX_FILE','GIT_COMMON_DIR',
                     'GIT_CONFIG_COUNT','GIT_OBJECT_DIRECTORY','GIT_ALTERNATE_OBJECT_DIRECTORIES'):
            self.env.pop(name,None)
        self.env.update(GIT_CONFIG_NOSYSTEM='1',GIT_CONFIG_GLOBAL=os.devnull,GIT_TERMINAL_PROMPT='0',
            GIT_AUTHOR_NAME='Controlled offline fixture',GIT_COMMITTER_NAME='Controlled offline fixture',
            GIT_AUTHOR_EMAIL='fixture@example.test',GIT_COMMITTER_EMAIL='fixture@example.test',
            GITHUB_RUN_ID='controlled-run',GITHUB_RUN_ATTEMPT='1',GITHUB_JOB='controlled-build',
            CHEZCAT_DECLARED_BUILD_TAG='v0.1.0')
        self.root=self.fixture('source')

    def git(self,root,*args):
        return subprocess.check_output(['git','-c','core.hooksPath='+str(self.base/'no-hooks'),
            '-c','commit.gpgsign=false',*args],cwd=root,env=self.env,stderr=subprocess.PIPE)

    def fixture(self,name):
        root=self.base/name
        for folder in ('src','tools','.github/workflows'):(root/folder).mkdir(parents=True)
        for name in ('verify_offline.py','capture_tests.py'):shutil.copyfile(TOOLS/name,root/'tools'/name)
        for name,text in {
            'Cargo.toml':'[package]\nname="controlled-offline"\nversion="0.1.0"\n',
            'src/main.rs':'// Controlled source; never compiled.\n',
            'SOURCE_REVISION':'$Format:%H$\n','Build.cmd':'@echo Controlled build fixture\n',
            '.gitattributes':'* text=auto eol=lf\n*.cmd text eol=crlf\n',
            '.github/workflows/release.yml':'name: Controlled workflow fixture\n',
            '.gitignore':'/results/\n/target/\n/ChezCat.exe\n**/__pycache__/\n',
        }.items():(root/name).write_bytes(text.encode())
        self.git(root,'init','-q')
        self.git(root,'add','.')
        self.git(root,'commit','-qm','Original controlled offline fixture')
        (root/'Build.cmd').unlink()
        self.git(root,'checkout-index','--index','--','Build.cmd')
        return root

    def invoke(self,*arguments,root=None,changes=None,success=True):
        result=subprocess.run([sys.executable,str(self.driver),str(TOOLS),str(root or self.root),*arguments],
            env={**self.env,**(changes or {})},capture_output=True,text=True,timeout=30)
        self.assertEqual(result.returncode,0 if success else 1,result.stdout+result.stderr)
        return result

    def pointer(self,root=None):
        return json.loads(((root or self.root)/'results/verification/latest-offline.json').read_text())

    def report(self,root=None):
        root=root or self.root
        return json.loads((root/self.pointer(root)['report']).read_text())

    def run_id(self,root=None):
        return Path(self.pointer(root)['report']).parent.name

    def assert_not_qualified(self,root=None):
        pointer=self.pointer(root)
        if 'report' in pointer:self.assertFalse(self.report(root)['passed'])
        else:self.assertEqual((pointer.get('passed'),pointer.get('state')),(False,'refused'))

    def commands(self,root=None):
        path=(root or self.root)/'results/commands.jsonl'
        return [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []

    def start(self,root=None):
        self.invoke('--phase','preflight',root=root)
        return self.run_id(root)

    def through(self,phase):
        run_id=self.start()
        for name in verification.PHASES[1:verification.PHASES.index(phase)+1]:
            self.invoke('--phase',name,'--run-id',run_id)
        return run_id

    def test_separate_process_phases_and_local_entry_share_the_complete_path(self):
        output=self.base/'github-output'
        self.invoke('--phase','preflight','--github-output',str(output))
        run_id=self.run_id()
        self.assertEqual(output.read_text(),'run_id='+run_id+'\n')
        for phase in verification.PHASES[1:]:
            self.assertFalse(self.report()['passed'])
            self.invoke('--phase',phase,'--run-id',run_id)
        split=self.report()
        self.assertTrue(split['passed'])
        expected=['license-acceptance','publication-boundary','publication-controls','trust-data','trust-data-controls',
                  'artifact-guards','version-parser-controls','capture-controls','compatibility-workflow-controls',
                  'build-identity-controls','normal','release','pe']+['journey-'+str(index) for index in range(len(verification.JOURNEYS))]
        self.assertEqual([row['name'] for row in split['runs']],expected)
        calls=self.commands()
        self.assertEqual([row['label'] for row in calls if not row['label'].startswith('journey-')],
                         [label for label in expected if not label.startswith('journey-')])
        self.assertCountEqual([row['label'] for row in calls],expected)
        normal=next(row for row in calls if row['label']=='normal')
        self.assertIn('--no-serial',normal['command']);self.assertIsNone(normal['timeout'])
        self.assertTrue(all(row['timeout']==(180 if row['label'].startswith('journey-') else 900)
                            for row in calls if row['label']!='normal'))
        local=self.fixture('local')
        self.invoke('all',root=local)
        self.assertTrue(self.report(local)['passed'])
        self.assertEqual([row['name'] for row in self.report(local)['runs']],expected)
        self.assertEqual(set(split),set(self.report(local)))
        self.invoke('--phase','journeys','--run-id',run_id,success=False)
        self.assertFalse(self.report()['passed'])

    def test_skipped_repeated_stale_and_interrupted_phases_are_terminal(self):
        for case in ('skipped','repeated','stale','interrupted'):
            with self.subTest(case=case):
                root=self.fixture(case);run_id=self.start(root)
                if case=='repeated':self.invoke('--phase','history','--run-id',run_id,root=root)
                if case=='interrupted':
                    path=root/Path(self.pointer(root)['report']).parent/'phase-state.json'
                    state=json.loads(path.read_text());state['state']='running';state['active_phase']='history'
                    path.write_text(json.dumps(state))
                selected='20000101T000000.000000Z-00000000' if case=='stale' else run_id
                phase='normal' if case=='skipped' else 'history'
                before=self.commands(root)
                self.invoke('--phase',phase,'--run-id',selected,root=root,success=False)
                self.invoke('--phase','history','--run-id',run_id,root=root,success=False)
                self.assertEqual(self.commands(root),before)
                self.assert_not_qualified(root)

    def test_normal_failure_never_retries_or_reaches_a_build(self):
        run_id=self.through('controls')
        self.invoke('--phase','normal','--run-id',run_id,changes={'OFFLINE_FIXTURE_MODE':'normal-failure'},success=False)
        failed=self.report();self.assertFalse(failed['passed'])
        self.assertEqual(failed['runs'][-1]['name'],'normal')
        before=self.commands()
        self.invoke('--phase','build','--run-id',run_id,success=False)
        self.assertEqual(self.commands(),before)
        self.assertFalse(any(row['label'] in ('serial','release') for row in before))

    def test_resume_rejects_changed_source_tools_commit_context_and_storage(self):
        for case in ('source','tool','attributes','commit','attempt','tag','storage'):
            with self.subTest(case=case):
                root=self.fixture('changed-'+case);run_id=self.start(root);changes={}
                if case in ('source','tool','attributes'):
                    name={'source':'src/main.rs','tool':'tools/capture_tests.py','attributes':'.gitattributes'}[case]
                    self.git(root,'update-index','--assume-unchanged',name)
                    with (root/name).open('a') as stream:stream.write('\n# Controlled hidden edit\n')
                    self.assertEqual(self.git(root,'status','--porcelain'),b'')
                if case=='commit':self.git(root,'commit','--allow-empty','-qm','Controlled new commit')
                if case=='attempt':changes['GITHUB_RUN_ATTEMPT']='2'
                if case=='tag':changes['CHEZCAT_DECLARED_BUILD_TAG']='v0.2.0'
                if case=='storage':changes['CHEZCAT_VERIFICATION_ROOT']=str(self.base/'other-evidence')
                before=self.commands(root)
                self.invoke('--phase','history','--run-id',run_id,root=root,changes=changes,success=False)
                self.assertEqual(self.commands(root),before)
                self.assert_not_qualified(root)

    def test_source_export_is_refused_before_commands_that_require_history(self):
        exported=self.base/'exported'
        shutil.copytree(self.root,exported,ignore=shutil.ignore_patterns('.git'))
        commit=self.git(self.root,'rev-parse','HEAD').decode().strip()
        (exported/'SOURCE_REVISION').write_text(commit+'\n')
        self.invoke('all',root=exported,success=False)
        self.assertEqual(self.report(exported)['source_commit'],commit)
        self.assert_not_qualified(exported)
        self.invoke('--phase','preflight',root=exported,success=False)
        self.assertEqual(self.commands(exported),[])
        self.assert_not_qualified(exported)

    def test_duplicate_completed_child_record_cannot_skip_into_the_next_phase(self):
        run_id=self.through('history');folder=self.root/Path(self.pointer()['report']).parent
        for name in ('phase-state.json','verification.json'):
            path=folder/name;value=json.loads(path.read_text());value['runs'].append(value['runs'][-1])
            path.write_text(json.dumps(value))
        before=self.commands()
        self.invoke('--phase','controls','--run-id',run_id,success=False)
        self.assertEqual(self.commands(),before)
        self.assert_not_qualified()

    def test_fresh_preflight_checks_committed_tools_and_invalidates_old_success(self):
        self.invoke('all');self.assertTrue(self.report()['passed'])
        old=self.run_id()
        self.git(self.root,'update-index','--assume-unchanged','tools/capture_tests.py')
        with (self.root/'tools/capture_tests.py').open('a') as stream:stream.write('\n# Controlled hidden edit\n')
        before=self.commands()
        self.invoke('--phase','preflight',success=False)
        self.assertNotEqual(self.run_id(),old)
        self.assertFalse(self.report()['passed'])
        self.assertEqual(self.commands(),before)

    def test_declared_crlf_checkout_is_bound_without_admitting_hidden_command_edits(self):
        self.assertIn(b'\r\n',(self.root/'Build.cmd').read_bytes())
        self.assertNotIn(b'\r',self.git(self.root,'show','HEAD:Build.cmd'))
        self.assertEqual(self.git(self.root,'status','--porcelain'),b'')
        run_id=self.start()
        self.git(self.root,'update-index','--assume-unchanged','Build.cmd')
        path=self.root/'Build.cmd';path.write_bytes(path.read_bytes()+b'@echo Changed controlled command\r\n')
        self.assertEqual(self.git(self.root,'status','--porcelain'),b'')
        before=self.commands()
        self.invoke('--phase','history','--run-id',run_id,success=False)
        self.assert_not_qualified()
        self.invoke('--phase','preflight',success=False)
        self.assert_not_qualified()
        self.assertEqual(self.commands(),before)

    def test_changed_release_executable_is_refused_before_pe(self):
        run_id=self.through('build')
        (self.root/'ChezCat.exe').write_bytes(b'Changed controlled executable')
        before=self.commands()
        self.invoke('--phase','pe','--run-id',run_id,success=False)
        self.assertEqual(self.commands(),before)
        self.assertFalse(self.report()['passed'])

    def test_final_qualification_requires_each_bound_nonempty_journey(self):
        for mode in ('bad-source','bad-exe','empty-checks','failed-check','duplicate-journey'):
            with self.subTest(mode=mode):
                root=self.fixture(mode)
                self.invoke('all',root=root,changes={'OFFLINE_FIXTURE_MODE':mode},success=False)
                self.assertFalse(self.report(root)['passed'])
                self.assertEqual(self.report(root)['runs'][-1]['name'],
                                 verification.phase_commands('journeys',root)[-1][0])

if __name__=='__main__':unittest.main()
