"""One owned native-readiness probe or fixed study; no exchange client or scoring."""
import argparse,hashlib,json,os,pathlib,signal,socket,subprocess,sys,time,shutil,zipfile
from rss_monitor import RssMonitor, POLICY, PROBE_SECONDS, UNVERIFIED_SECONDS, LIMITS
ROOT=pathlib.Path(__file__).resolve().parents[4]
SETTINGS=ROOT/'versions/v2/audits/evidence/live-validation-pilot-2026-12-04/settings.snapshot'
BASE=ROOT/'versions/v2/.runtime/native-studies'

def atomic(path,value):
    tmp=path.with_suffix('.tmp');tmp.write_text(json.dumps(value,indent=2)+'\n');tmp.replace(path)

def request(path,command):
    with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as s:
        s.settimeout(.5);s.connect(str(path));s.sendall((command+'\n').encode())
        end=time.monotonic()+1;data=bytearray()
        while b'\n' not in data:
            if time.monotonic()>=end:raise RuntimeError('CONTROL_DEADLINE')
            block=s.recv(4096)
            if not block:raise RuntimeError('CONTROL_INCOMPLETE')
            data.extend(block)
            if len(data)>256*1024:raise RuntimeError('CONTROL_FRAME_BUDGET')
        if data.startswith(b'ERROR|'):raise RuntimeError('CONTROL_REJECTED: '+data[:256].decode(errors='replace'))
        return bytes(data)

def retire(p):
    if p.poll() is not None:return
    try:os.killpg(p.pid,signal.SIGTERM)
    except ProcessLookupError:pass
    try:p.wait(timeout=3)
    except subprocess.TimeoutExpired:
        try:os.killpg(p.pid,signal.SIGKILL)
        except ProcessLookupError:pass
        p.wait(timeout=2)

def payload_size(root):
    total=0
    for p in root.rglob('*'):
        try:
            if p.is_file() and p.name not in ['v2-runtime-service','sources.zip']:total+=p.stat().st_size
        except FileNotFoundError:pass  # Atomic status replacement; no archive or second owner.
    return total

def source_inventory():
    paths=list((ROOT/'versions/v2/crates').rglob('*.rs'))+list((ROOT/'versions/v2/crates').rglob('Cargo.toml'))
    paths+=[ROOT/'versions/v2/Cargo.toml',ROOT/'versions/v2/Cargo.lock',pathlib.Path(__file__),
        pathlib.Path(__file__).with_name('check_control.py'),
        ROOT/'versions/v2/contracts/manifests/live-procedure-study.md',
        ROOT/'versions/v2/contracts/manifests/sampled-procedure-study.md',
        ROOT/'versions/v2/contracts/manifests/calendar-procedure-study-v3.md',
        ROOT/'versions/v2/theory/calendar-dependence.md',
        ROOT/'versions/v2/contracts/manifests/native-reference-acceptance.md',
        pathlib.Path(__file__).with_name('check_sampled_control.py'),
        pathlib.Path(__file__).with_name('check_calendar_control.py'),
        pathlib.Path(__file__).with_name('rss_monitor.py'),
        pathlib.Path(__file__).with_name('check_rss_monitor.py'),
        pathlib.Path(__file__).with_name('check_rss_supervision.py'),
        ROOT/'versions/v2/contracts/manifests/rss-supervision.md',
        ROOT/'openspec/project/roadmap.md',ROOT/'openspec/changes/rebuild-headless-market-workstation/tasks.md']
    return {str(p.relative_to(ROOT)):hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(paths)}

def interruption_receipt(run,reason):
    pending=set();complete=True
    for name in ['origins.jsonl','labels.jsonl']:
        path=run/'study'/name
        if not path.exists():continue
        with path.open() as stream:
            for line in stream:
                try:row=json.loads(line)
                except json.JSONDecodeError:complete=False;continue
                kind=row.get('type')
                if kind not in ['native_origin','terminal_label']:continue
                i=row.get('index')
                if not isinstance(i,int) or not 0<=i<4096:raise RuntimeError('TERMINATION_INDEX_LIMIT')
                if kind=='native_origin':pending.add(i)
                else:pending.discard(i)
    receipt={'reason':reason,'terminated_at_us':time.time_ns()//1000,'censored_native_indices':sorted(pending),
        'ledger_complete':complete,'result_policy':'no endpoint invented; no restoration','predictive_admission':False}
    atomic(run/'termination.json',receipt)
    return receipt

def execution_limit(config):
    return 180 if config['mode']=='readiness' else 112*3600+(30 if config.get('protocol') in ['adaptive-live-clock-sampled-study-v2','adaptive-live-calendar-study-v3'] else 60)

def select_protocol(mode,sampled,calendar):
    if sampled and calendar:raise ValueError('CONFLICTING_STUDY_PROTOCOLS')
    if (sampled or calendar) and mode!='study':raise ValueError('PROTOCOL_REQUIRES_STUDY_MODE')
    if calendar:return 'adaptive-live-calendar-study-v3'
    return 'adaptive-live-clock-sampled-study-v2' if sampled else 'adaptive-live-clock-study-v1'

def study_environment(config,run,study,sock):
    protocol=config.get('protocol','adaptive-live-clock-study-v1')
    if protocol not in ['adaptive-live-clock-study-v1','adaptive-live-clock-sampled-study-v2','adaptive-live-calendar-study-v3']:
        raise ValueError('UNSUPPORTED_STUDY_PROTOCOL')
    env=os.environ.copy();env.pop('V2_C1_QUALIFICATION_DIR',None)
    env.update(V2_LIVE_STUDY_PROTOCOL=protocol,V2_RUNTIME_SOCKET=str(sock),V2_SETTINGS_PATH=str(run/'settings.snapshot'),
        V2_DATASET_PATH=str(run/'datasets'),V2_MARKET_LIVE='0',V2_LIVE_STUDY_DIR=str(study),
        V2_LIVE_STUDY_START_US=str(config['start_us']),V2_EVIDENCE_RESOURCE_POLICY=config['resource_policy'])
    return env

def supervise(run):
    config=json.loads((run/'run.json').read_text());sock=pathlib.Path(config['socket']);study=run/'study'
    monotonic_start=time.monotonic();limit=execution_limit(config)
    env=study_environment(config,run,study,sock)
    enabled=False;service=None;reason='STARTUP';peaks={};previous=-1;last_status=None;rss=None
    def interrupted(signum,frame):raise RuntimeError('SUPERVISOR_INTERRUPTED')
    signal.signal(signal.SIGTERM,interrupted);signal.signal(signal.SIGINT,interrupted)
    try:
        with (run/'service.log').open('wb') as log:
            service=subprocess.Popen([str(run/'v2-runtime-service')],cwd=ROOT,env=env,stdout=log,stderr=subprocess.STDOUT,start_new_session=True)
            rss=RssMonitor(os.getpid(),service.pid,monotonic_start);peaks=rss.peaks
            atomic(run/'pids.json',{'supervisor':os.getpid(),'service':service.pid})
            while not sock.exists():
                if service.poll() is not None:raise RuntimeError('SERVICE_STARTUP_EXIT')
                if time.monotonic()-monotonic_start>=30:raise RuntimeError('STARTUP_TIMEOUT')
                rss.poll(time.monotonic)
                time.sleep(.05)
            if time.monotonic()-monotonic_start>=30:raise RuntimeError('STARTUP_TIMEOUT')
            rss.check_authority(time.monotonic())
            for command in ['APPLY','MARKET_TOGGLE','OPEN']:
                request(sock,command)
                if command=='MARKET_TOGGLE':enabled=True
            while True:
                if service.poll() is not None:raise RuntimeError('SERVICE_EXIT')
                if (study/'worker-error.txt').exists():raise RuntimeError((study/'worker-error.txt').read_text()[:256])
                if (run/'stop-requested').exists():reason='OPERATOR_INTERRUPTION';break
                elapsed=time.monotonic()-monotonic_start
                if elapsed>=limit:reason='READINESS_CUTOFF' if config['mode']=='readiness' else 'ABSOLUTE_STUDY_LIMIT';break
                rss.poll(time.monotonic)
                if payload_size(run)>16*1024**2:raise RuntimeError('DISK_LIMIT')
                if (run/'sources.zip').exists() and (run/'sources.zip').stat().st_size>4*1024**2:raise RuntimeError('SOURCE_ARCHIVE_LIMIT')
                if (run/'service.log').stat().st_size>256*1024:raise RuntimeError('LOG_LIMIT')
                if (run/'supervisor.log').exists() and (run/'supervisor.log').stat().st_size>256*1024:raise RuntimeError('SUPERVISOR_LOG_LIMIT')
                if hashlib.sha256((run/'settings.snapshot').read_bytes()).hexdigest()!=config['settings_sha256']:raise RuntimeError('SETTINGS_FILE_CHANGED')
                if any((run/'datasets').rglob('*.parquet')):raise RuntimeError('UNEXPECTED_RAW_RECORDING')
                if (study/'status.json').exists():
                    last_status=json.loads((study/'status.json').read_text())
                    age=time.time_ns()//1000-last_status['assessed_at_us']
                    if age<0 or age>30_000_000:raise RuntimeError('STUDY_HEARTBEAT_EXPIRED')
                    if int(elapsed)//30!=previous:
                        previous=int(elapsed)//30
                        summary={k:last_status.get(k) for k in ['state','recorded','mature','c1_eligible','last_input_reasons','native_quality']}
                        atomic(run/'monitor.json',{'elapsed_seconds':round(elapsed),'native':summary,'sampled_rss_peaks':peaks,
                            'rss_observation':rss.snapshot(time.monotonic())})
                        if config['mode']=='readiness' or previous%120==0:
                            print(json.dumps({'elapsed_seconds':round(elapsed),'native':summary}),flush=True)
                    if last_status['state'] in ['Rejected','Inconclusive']:
                        reason='TERMINAL_'+last_status['state'].upper();break
                    if last_status['state']=='ACCEPTED_HANDOFF':
                        rss.check_authority(time.monotonic())
                        reason='ACCEPTED_HANDOFF';break
                elif elapsed>30:raise RuntimeError('MISSING_NATIVE_STATUS')
                time.sleep(1)
    except Exception as e:reason=str(e)[:512]
    finally:
        if rss is not None:rss.close()
        handoff=reason=='ACCEPTED_HANDOFF' and config['mode']=='study'
        if not handoff:
            if enabled:
                for command in ['CLOSE','MARKET_TOGGLE']:
                    try:request(sock,command)
                    except Exception:pass
            # Allow native stop/censor publication without extending the research window.
            grace=time.monotonic()+2
            while service is not None and service.poll() is None and time.monotonic()<grace and not (study/'report.json').exists():
                time.sleep(.05)
            if service is not None:retire(service)
            interruption_receipt(run,reason)
        result={'outcome':reason,'mode':config['mode'],'elapsed_seconds':time.monotonic()-monotonic_start,
            'peak_sampled_rss_bytes':peaks,'rss_observation':rss.snapshot(time.monotonic()) if rss is not None else None,
            'source_settings_unchanged':(run/'settings.snapshot').read_bytes()==SETTINGS.read_bytes(),
            'service_stopped':service is None or service.poll() is not None,'normal_service_handoff':handoff,
            'last_native_status':last_status,'raw_archive':False,'pending_on_interruption':'terminal termination receipt; never repaired',
            'no_automatic_retry':True,'predictive_admission':bool(handoff)}
        atomic(run/'result.json',result);print(json.dumps(result),flush=True)
        if not handoff:
            for file in [run/'v2-runtime-service',sock]:
                if file.exists():file.unlink()

def main():
    p=argparse.ArgumentParser();p.add_argument('action',choices=['start','supervise','status','stop']);p.add_argument('--mode',choices=['readiness','study'],default='readiness');p.add_argument('--binary');p.add_argument('--run');p.add_argument('--foreground',action='store_true');p.add_argument('--sampled',action='store_true');p.add_argument('--calendar',action='store_true');args=p.parse_args()
    if args.action=='start':
        if not args.binary:raise ValueError('BINARY_REQUIRED')
        protocol=select_protocol(args.mode,args.sampled,args.calendar)
        stamp=time.time_ns();run=BASE/f'{args.mode}-{stamp}';run.mkdir(parents=True,mode=0o700)
        shutil.copyfile(SETTINGS,run/'settings.snapshot');os.chmod(run/'settings.snapshot',0o600)
        shutil.copy2(args.binary,run/'v2-runtime-service')
        manifest={'socket':f'/tmp/unicorm-622-{stamp}.sock','mode':args.mode,'start_us':time.time_ns()//1000,'source_sha256':source_inventory(),
            'binary_sha256':hashlib.sha256((run/'v2-runtime-service').read_bytes()).hexdigest(),
            'settings_sha256':hashlib.sha256(SETTINGS.read_bytes()).hexdigest(),'horizon_us':600_000_000,'resource_policy':'active-window-v1',
            'protocol':protocol,
            'rss_observation_policy':{'version':POLICY,'probe_seconds':PROBE_SECONDS,
                'max_unverified_seconds':UNVERIFIED_SECONDS,'limits_bytes':LIMITS},
            'head':subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True,timeout=5).strip(),
            'purpose':'native operational support only; no empirical admission' if args.mode=='readiness' else 'ONE fixed adaptive-procedure study'}
        if args.mode=='study':
            with zipfile.ZipFile(run/'sources.zip','w',compression=zipfile.ZIP_DEFLATED) as archive:
                for name in manifest['source_sha256']:archive.write(ROOT/name,name)
            if (run/'sources.zip').stat().st_size>4*1024**2:raise RuntimeError('SOURCE_ARCHIVE_LIMIT')
            with zipfile.ZipFile(run/'sources.zip') as archive:
                for name,digest in manifest['source_sha256'].items():
                    if hashlib.sha256(archive.read(name)).hexdigest()!=digest:raise RuntimeError('SOURCE_CHANGED_BEFORE_START')
            manifest['source_archive_sha256']=hashlib.sha256((run/'sources.zip').read_bytes()).hexdigest()
        manifest['disk_limits_bytes']={'trial':16*1024**2,'source_archive':4*1024**2,'aggregate':20*1024**2}
        manifest['start_us']=time.time_ns()//1000
        atomic(run/'run.json',manifest);print(json.dumps({'run':str(run),'mode':args.mode}),flush=True)
        if args.foreground:supervise(run)
        else:
            with (run/'supervisor.log').open('wb') as log:
                child=subprocess.Popen([sys.executable,__file__,'supervise','--run',str(run)],cwd=ROOT,stdout=log,stderr=subprocess.STDOUT,start_new_session=True)
            print(json.dumps({'supervisor_pid':child.pid}),flush=True)
    else:
        if not args.run:raise ValueError('RUN_REQUIRED')
        run=pathlib.Path(args.run).resolve()
        if run.parent!=BASE.resolve() or not (run/'run.json').exists():raise ValueError('UNOWNED_RUN')
        if args.action=='supervise':supervise(run)
        elif args.action=='stop':(run/'stop-requested').write_text('operator requested stop\n')
        else:
            for name in ['result.json','study/status.json','study/worker-error.txt']:
                path=run/name
                if path.exists():print(name,path.read_text())
if __name__=='__main__':main()
