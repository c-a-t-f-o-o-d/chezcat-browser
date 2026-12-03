"""Normal Windows verification from exact clean Git source.

Uses fixed local fixtures, with no device or public probes. The full publication
history gate requires Git; this command does not replace source-ZIP build support.
"""
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import uuid
import capture_tests

ROOT=Path(__file__).resolve().parents[1]
JOURNEYS=[['check_input_harness.py'],['check_input_harness.py','--event-namespace'],
 ['check_input_harness.py','--attribute-nodes'],['check_address_search.py'],
 ['check_stylesheet_harness.py'],['check_dispatch_harness.py'],['check_video_harness.py'],
 ['check_audio_harness.py'],['check_av_harness.py'],['check_authored_video_harness.py'],['check_media_interface_harness.py'],['check_media_controls_harness.py'],
 ['check_source_replacement_harness.py'],['check_animation_harness.py'],['check_license_acceptance.py'],
 ['check_navigation_harness.py'],['check_network_media_harness.py'],
 ['check_network_media_tls_harness.py'],['check_interframe_harness.py'],['check_background_harness.py'],
 ['check_authored_av_harness.py'],['check_network_authored_av_harness.py'],['check_stylesheet_origin_harness.py'],['check_media_viewport_harness.py'],['check_about_harness.py']]

def committed_identity(commit,root,included):
    """Read selected immutable blobs, including edits hidden by index flags."""
    entries=[]
    for row in subprocess.check_output(['git','ls-tree','-rz',commit],cwd=root).split(b'\0'):
        if not row:continue
        meta,raw_name=row.split(b'\t',1);mode,kind,oid=meta.split();name=raw_name.decode('utf-8')
        if included(name):
            if mode not in [b'100644',b'100755'] or kind!=b'blob':raise ValueError('Compilation inputs must be tracked regular files.')
            entries.append((name,oid))
    result={}
    with subprocess.Popen(['git','cat-file','--batch'],cwd=root,stdin=subprocess.PIPE,stdout=subprocess.PIPE) as process:
        for name,oid in entries:
            process.stdin.write(oid+b'\n');process.stdin.flush()
            header=process.stdout.readline().split()
            if len(header)!=3 or header[:2]!=[oid,b'blob']:raise ValueError('Invalid committed input identity.')
            size=int(header[2])
            digest=hashlib.sha256()
            while size:
                part=process.stdout.read(min(size,1024*1024))
                if not part:raise ValueError('Truncated committed input.')
                digest.update(part);size-=len(part)
            if process.stdout.read(1)!=b'\n':raise ValueError('Invalid committed input framing.')
            result[name]=digest.hexdigest()
        process.stdin.close()
        if process.wait()!=0:raise ValueError('Cannot read committed inputs.')
    return result

def committed_source_identity(commit,root=None):
    def included(name):
        return name in ['Cargo.toml','Cargo.lock','build.rs','LICENSE','LICENSE_SCOPE.md','THIRD_PARTY_NOTICES.md','SOURCE_REVISION','rust-toolchain','rust-toolchain.toml','.cargo/config','.cargo/config.toml'] or name.startswith(('src/','data/','resources/','assets/','pages/','trust/','tools/fixtures/','tools/reference/'))
    return committed_identity(commit,root or ROOT,included)

def tool_input(name):
    path=Path(name)
    return name in ('.gitattributes','Build.cmd','.github/workflows/release.yml') or (
        len(path.parts)==2 and path.parts[0]=='tools' and path.suffix in ('.py','.rs'))

def tool_identity():
    paths=[ROOT/'.gitattributes',ROOT/'Build.cmd',ROOT/'.github/workflows/release.yml',*(ROOT/'tools').glob('*.py'),*(ROOT/'tools').glob('*.rs')]
    result={}
    for path in paths:
        if not path.is_file():raise ValueError('Verification tool input is missing.')
        capture_tests.checked_output_path(path)
        result[path.relative_to(ROOT).as_posix()]=capture_tests.sha256(path)
    return result

def committed_tool_identity(commit):
    return committed_identity(commit,ROOT,tool_input)

def git_state():
    try:
        top=Path(subprocess.check_output(['git','rev-parse','--show-toplevel'],cwd=ROOT,text=True,stderr=subprocess.DEVNULL).strip()).resolve()
        if top!=ROOT.resolve():raise ValueError('not this repository')
        return (subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True).strip(),
                bool(subprocess.check_output(['git','status','--porcelain'],cwd=ROOT)))
    except (OSError,subprocess.CalledProcessError,ValueError):
        revision=(ROOT/'SOURCE_REVISION').read_text(encoding='utf-8').strip()
        return (revision if re.fullmatch('[0-9a-f]{40}',revision) else None,None)

def build_identity(source):
    commit,dirty=git_state()
    version=re.search(r'^version\s*=\s*"([^"]+)"',(ROOT/'Cargo.toml').read_text(encoding='utf-8'),re.M)[1]
    return {'source_commit':commit,'dirty':dirty,'cargo_version':version,
      'compiler':subprocess.check_output(['rustup','run','1.99.1','rustc','-vV'],cwd=ROOT,text=True),
      'python':sys.version.split()[0],'source_identity':source,'output_configuration':capture_tests.output_configuration(ROOT),
      'source_map_sha256':hashlib.sha256(json.dumps(source,sort_keys=True,separators=(',',':')).encode()).hexdigest(),
      'executable_sha256':capture_tests.sha256(ROOT/'ChezCat.exe'),
      'scope':'Build identity only; no reproducibility or security certification.'}

PHASES=('preflight','history','controls','normal','build','pe','journeys')
RUN_NAME=r'\d{8}T\d{6}\.\d{6}Z-[0-9a-f]{8}'
OVERRIDES=('RUST_TEST_THREADS','RUST_MIN_STACK','RUSTUP_TOOLCHAIN','RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS',
           'RUSTC','RUSTC_WRAPPER','RUSTC_WORKSPACE_WRAPPER','CARGO_BUILD_TARGET')

def phase_commands(phase,folder):
    return {
      'preflight':[('license-acceptance',[sys.executable,'tools/accept_license.py','--check'])],
      'history':[('publication-boundary',[sys.executable,'tools/check_publication.py'])],
      'controls':[('publication-controls',[sys.executable,'tools/check_publication_controls.py']),
        ('trust-data',[sys.executable,'tools/generate_trust.py']),
        ('trust-data-controls',[sys.executable,'tools/check_trust_data.py']),
        ('artifact-guards',[sys.executable,'tools/check_release_bundle.py']),
        ('version-parser-controls',[sys.executable,'tools/check_product_version.py']),
        ('capture-controls',[sys.executable,'tools/check_capture_tests.py','--output',str(folder/'capture-controls.json')]),
        ('compatibility-workflow-controls',[sys.executable,'tools/check_compatibility_workflow_controls.py']),
        ('build-identity-controls',[sys.executable,'tools/check_build_identity_controls.py','--output',str(folder/'build-identity-controls')])],
      'normal':[('normal',[sys.executable,'tools/capture_tests.py','--toolchain','1.99.1','--no-serial'])],
      'build':[('release',['rustup','run','1.99.1','cmd.exe','/d','/c','Build.cmd'])],
      'pe':[('pe',[sys.executable,'tools/check_windows_pe.py','--output',str(folder/'pe.json')])],
      'journeys':[('journey-'+str(index),[sys.executable,'tools/'+args[0],*args[1:]]) for index,args in enumerate(JOURNEYS)],
    }[phase]

def execution_context():
    return {name:os.environ.get(name) for name in (
        'GITHUB_RUN_ID','GITHUB_RUN_ATTEMPT','GITHUB_JOB','CHEZCAT_DECLARED_BUILD_TAG')} | {
        'python':sys.version,'python_executable':str(Path(sys.executable).resolve())}

def pointer_for(folder):
    return {'report':capture_tests.evidence_reference(folder/'verification.json',ROOT),
            'build_info':capture_tests.evidence_reference(folder/'build-info.json',ROOT)}

def save_pending(folder,state):
    capture_tests.write_json(folder/'phase-state.json',state)
    report={name:state[name] for name in ('state','source_commit','runs','source_before','reason','override_names','dirty') if name in state}
    capture_tests.write_json(folder/'verification.json',{'passed':False,**report})
    capture_tests.write_json(ROOT/'results/verification/latest-offline.json',pointer_for(folder))

def new_run(configuration):
    run_id=datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%S.%fZ')+'-'+uuid.uuid4().hex[:8]
    folder=capture_tests.verification_root(ROOT)/'offline'/run_id
    folder.mkdir(parents=True)
    state={'schema_version':1,'run_id':run_id,'source_root':str(ROOT.resolve()),
           'configuration':configuration,'context':execution_context(),'state':'ready',
           'completed':[],'runs':[],'source_commit':None}
    save_pending(folder,state)
    return folder,state

def resume_run(previous,run_id):
    if not isinstance(run_id,str) or not re.fullmatch(RUN_NAME,run_id):
        raise ValueError('An exact run ID from a fresh preflight is required.')
    folder=capture_tests.checked_output_path(capture_tests.verification_root(ROOT)/'offline'/run_id)
    if previous!=pointer_for(folder):raise ValueError('The selected run is not the current verification run.')
    state=json.loads((folder/'phase-state.json').read_text(encoding='utf-8'))
    report=json.loads((folder/'verification.json').read_text(encoding='utf-8'))
    if state.get('schema_version')!=1 or state.get('run_id')!=run_id or report.get('runs')!=state.get('runs'):
        raise ValueError('Run state and retained verification report disagree.')
    return folder,state

def prepare_identity(state):
    commit,dirty=git_state()
    state.update(source_commit=commit,dirty=dirty,source_before=capture_tests.source_identity(ROOT))
    overrides=[name for name in OVERRIDES if os.environ.get(name)]
    if dirty is not False or not isinstance(commit,str) or not re.fullmatch('[0-9a-f]{40}',commit) or overrides:
        state['override_names']=overrides
        raise ValueError('Clean normal verification requires an exact clean Git checkout and no listed build/test overrides.')
    if committed_source_identity(commit)!=state['source_before']:
        raise ValueError('Compilation inputs differ from committed bytes, including hidden or untracked edits.')
    state['tools']=tool_identity()
    committed_tools=committed_tool_identity(commit)
    canonical_tools=dict(state['tools'])
    if 'Build.cmd' in canonical_tools:
        # Git's declared CMD checkout uses CRLF; its committed text uses LF.
        # Only this initial comparison normalizes it. Resume binds raw bytes.
        attributes=(ROOT/'.gitattributes').read_bytes()
        if hashlib.sha256(attributes).hexdigest()!=committed_tools.get('.gitattributes'):
            raise ValueError('Verification checkout attributes differ from committed bytes.')
        if re.search(rb'^\*\.cmd\s+text\s+eol=crlf\s*$',attributes,re.M):
            command=(ROOT/'Build.cmd').read_bytes()
            if hashlib.sha256(command).hexdigest()!=state['tools']['Build.cmd']:
                raise ValueError('Verification command changed during preflight.')
            canonical_tools['Build.cmd']=hashlib.sha256(command.replace(b'\r\n',b'\n')).hexdigest()
    if committed_tools!=canonical_tools:
        raise ValueError('Verification tools differ from committed bytes.')

def check_identity(state):
    source=capture_tests.source_identity(ROOT)
    if (state['source_root']!=str(ROOT.resolve()) or state['configuration']!=capture_tests.output_configuration(ROOT)
            or state['context']!=execution_context() or git_state()!=(state['source_commit'],False)
            or any(os.environ.get(name) for name in OVERRIDES)
            or source!=state['source_before'] or tool_identity()!=state['tools']):
        raise ValueError('Verification source, tools, execution context or output configuration changed.')
    return source

def run_command(label,argv,folder,timeout):
    row={'name':label,**capture_tests.execute(argv,folder/(label+'.log'),ROOT,timeout)}
    print(label+': '+row['state'],flush=True)
    return row

def completed_rows(state,phases,folder):
    expected=[label for phase in phases for label,_ in phase_commands(phase,folder)]
    return (isinstance(state.get('runs'),list) and [row.get('name') for row in state['runs']]==expected
            and all(row.get('state')=='completed' and row.get('exit_code')==0 for row in state['runs']))

def finish_run(folder,state):
    before=state['source_before'];expected_exe=state['executable_sha256'];runs=state['runs']
    if state['completed']!=list(PHASES) or not completed_rows(state,PHASES,folder):
        raise ValueError('Qualification requires every phase and child command exactly once in order.')
    def journey(row):
        log=(folder/(row['name']+'.log')).read_text(encoding='utf-8',errors='replace')
        evidence=re.findall(r'Evidence: (.+)',log)
        if len(evidence)!=1:return {'valid':False}
        path=Path(evidence[0].strip()).resolve()
        if not path.is_relative_to(capture_tests.verification_root(ROOT)):return {'valid':False}
        manifest=json.loads((path/'manifest.json').read_text(encoding='utf-8'))
        checks=manifest.get('checks')
        valid=(manifest.get('executable_sha256',manifest.get('exe_sha256'))==expected_exe
               and manifest.get('source_before')==before and manifest.get('source_after')==before
               and isinstance(checks,dict) and bool(checks) and all(value is True for value in checks.values()))
        return {'valid':valid,'manifest':capture_tests.evidence_reference(path/'manifest.json',ROOT),'sha256':capture_tests.sha256(path/'manifest.json')}
    journey_records=[journey(row) for row in runs if row['name'].startswith('journey-')]
    after=check_identity(state)
    passed=(before==after and capture_tests.sha256(ROOT/'ChezCat.exe')==expected_exe
            and len(journey_records)==len(JOURNEYS) and all(r['valid'] for r in journey_records)
            and len({r.get('manifest') for r in journey_records})==len(JOURNEYS))
    identity=build_identity(after);capture_tests.write_json(folder/'build-info.json',identity)
    passed=(passed and identity['source_commit']==state['source_commit'] and identity['dirty'] is False
            and identity['executable_sha256']==expected_exe)
    report={'passed':passed,'runs':runs,'journeys':journey_records,'source_before':before,'source_after':after,
       'executable_sha256':identity['executable_sha256'],'source_commit':identity['source_commit'],'output_configuration':state['configuration'],
       'scope':f'Normal suite, release, PE and {len(JOURNEYS)} fixed local App/input journeys. No public service/audio device/native desktop claim.'}
    state['state']='complete' if passed else 'failed'
    capture_tests.write_json(folder/'phase-state.json',state)
    capture_tests.write_json(folder/'verification.json',report)
    capture_tests.write_json(ROOT/'results/verification/latest-offline.json',pointer_for(folder))
    print('Report: '+str(folder/'verification.json'))
    return passed

def execute_phase(phase,folder,state):
    index=PHASES.index(phase)
    if state['state']!='ready' or state['completed']!=list(PHASES[:index]) or not completed_rows(state,PHASES[:index],folder):
        raise ValueError('A phase was skipped, repeated, interrupted or already failed.')
    if phase!='preflight':check_identity(state)
    state.update(state='running',active_phase=phase);save_pending(folder,state)
    if phase=='preflight':
        prepare_identity(state);save_pending(folder,state)
    if phase in ('pe','journeys') and capture_tests.sha256(ROOT/'ChezCat.exe')!=state['executable_sha256']:
        raise ValueError('The release executable changed between verification phases.')
    commands=phase_commands(phase,folder)
    if phase=='journeys':
        with ThreadPoolExecutor(max_workers=4) as pool:
            state['runs'].extend(pool.map(lambda item:run_command(*item,folder,180),commands))
        save_pending(folder,state)
    else:
        for label,argv in commands:
            # Capture owns its child-stage deadlines; a normal failure is terminal.
            row=run_command(label,argv,folder,None if label=='normal' else 900)
            state['runs'].append(row);save_pending(folder,state)
            if row['state']!='completed' or row.get('exit_code')!=0:
                state['state']='failed';save_pending(folder,state);return False
    if not completed_rows(state,PHASES[:index+1],folder):
        state['state']='failed';save_pending(folder,state);return False
    if phase=='build':state['executable_sha256']=capture_tests.sha256(ROOT/'ChezCat.exe')
    state['completed'].append(phase);state['state']='ready';state.pop('active_phase',None)
    if phase=='journeys':return finish_run(folder,state)
    save_pending(folder,state)
    return True

def main(argv=()):
    pointer=ROOT/'results/verification/latest-offline.json'
    pointer.parent.mkdir(parents=True,exist_ok=True)
    try:previous=json.loads(pointer.read_text(encoding='utf-8'))
    except (OSError,ValueError):previous=None
    # Even invalid arguments or a stale resume cannot leave an old passing pointer.
    capture_tests.write_json(pointer,{'passed':False,'state':'preparing-output'})
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--phase',choices=PHASES)
    parser.add_argument('--run-id')
    parser.add_argument('--github-output',type=Path,help='preflight only: append the fresh run_id output')
    args=parser.parse_args(argv)
    folder=state=None
    try:
        configuration=capture_tests.output_configuration(ROOT)
        if args.phase in (None,'preflight'):
            if args.run_id or args.github_output and args.phase!='preflight':
                raise ValueError('A new verification starts without a previous run ID.')
            folder,state=new_run(configuration)
        else:
            if args.github_output:raise ValueError('Only preflight emits a run ID.')
            folder,state=resume_run(previous,args.run_id)
        phases=PHASES if args.phase is None else (args.phase,)
        for phase in phases:
            if not execute_phase(phase,folder,state):return 1
        if args.github_output:
            with args.github_output.open('a',encoding='utf-8') as output:output.write('run_id='+state['run_id']+'\n')
        return 0
    except (OSError,ValueError,KeyError,TypeError,subprocess.SubprocessError,KeyboardInterrupt) as error:
        if state is not None:
            state.update(state='refused',reason=str(error));save_pending(folder,state)
        else:
            capture_tests.write_json(pointer,{'passed':False,'state':'refused','reason':str(error)})
        print('Offline verification refused; latest success invalidated.',flush=True)
        return 1

if __name__=='__main__':raise SystemExit(main(sys.argv[1:]))
