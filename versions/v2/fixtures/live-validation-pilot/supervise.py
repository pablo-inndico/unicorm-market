"""One owned real-service pilot; bounded process lifetime, RSS and trial files."""
import hashlib,json,os,pathlib,selectors,signal,subprocess,sys,time,shutil
ROOT=pathlib.Path(__file__).resolve().parents[4]
TARGET=pathlib.Path('/tmp/unicorm-real-validation-target/debug')
OUT=ROOT/'versions/v2/audits/evidence/live-validation-pilot-2026-12-04'
RUN=pathlib.Path('/tmp')/f'unicorm-real-pilot-{os.getpid()}'
MAX_DISK=2*1024*1024

def retire(p):
    if p is None:return
    if p.poll() is None:
        try:os.killpg(p.pid,signal.SIGTERM)
        except ProcessLookupError:p.wait(timeout=1);return
        try:p.wait(timeout=3)
        except subprocess.TimeoutExpired:
            try:os.killpg(p.pid,signal.SIGKILL)
            except ProcessLookupError:pass
            p.wait(timeout=2)

def claim_attempt(root):
    root.mkdir(parents=True,exist_ok=True)
    if (root/'run-result.json').exists():raise FileExistsError('ONE_ATTEMPT_ALREADY_RECORDED')
    with (root/'attempt-started.json').open('x') as f:
        json.dump({'pid':os.getpid(),'started_utc_unix_ns':time.time_ns(),'one_attempt':True},f)
        f.flush();os.fsync(f.fileno())

def work_deadline(started):return started+945

def claim_startup_correction(root):
    previous=json.loads((root/'run-result.json').read_text())
    registered=json.loads((root/'preregistration.json').read_text())
    expected={'versions/v2/fixtures/live-validation-pilot/src/main.rs':'64c00887ea21ee2a32f6ec0668aadb37061e2696f16af09d8075ec7b44fec2ad',
        'versions/v2/fixtures/live-validation-pilot/supervise.py':'d2b352793603dacffc2463ffa9eed9596805ebc5c09f92a643876612ffec1b25'}
    if any(registered['sources'].get(p)!=h for p,h in expected.items()):raise RuntimeError('UNKNOWN_STARTUP_SOURCE')
    if hashlib.sha256((root/'settings.snapshot').read_bytes()).hexdigest()!=registered['settings_sha256']:raise RuntimeError('SETTINGS_CHANGED')
    if previous['outcome']!='CLIENT_EXIT' or (root/'observations.json').exists():
        raise RuntimeError('NOT_A_BEFORE_CAPTURE_CLIENT_STARTUP')
    with (root/'startup-correction-started.json').open('x') as f:
        json.dump({'reason':'OPEN preceded CLOSED-only MARKET_TOGGLE; rejected before source activation','preserves_settings':True,'capture_attempts_before':0,'no_source_or_score_retry':True},f)
        f.flush();os.fsync(f.fileno())
    archived=root/'startup-failure';archived.mkdir()
    for name in ['attempt-started.json','preregistration.json','prepared.json','run-result.json','service.log','settings.snapshot']:
        shutil.copyfile(root/name,archived/name)

def claim_placeholder_correction(root):
    prior=json.loads((root/'observations.json').read_text())
    if prior['operational_outcome']!='SOURCE_UNAVAILABLE' or prior['last_market_reason']!='waiting for public market data' or any(r['streaming'] or r['sequence'] or r['bid_levels'] or r['ask_levels'] for r in prior['samples']):
        raise RuntimeError('NOT_THE_INITIAL_PLACEHOLDER_DEFECT')
    deadline=prior['samples'][0]['observed_at_us']+899_000_000
    if time.time_ns()//1000>=deadline:raise RuntimeError('ORIGINAL_WINDOW_ENDED')
    with (root/'placeholder-correction-started.json').open('x') as f:
        json.dump({'reason':'startup waiting placeholder misclassified; not a known source refusal','original_window_deadline_us':deadline,'no_new_900s_window':True},f)
        f.flush();os.fsync(f.fileno())
    archived=root/'placeholder-failure';archived.mkdir()
    for name in ['preregistration.json','run-result.json','observations.json','client.log','service.log','settings.snapshot']:
        shutil.copyfile(root/name,archived/name)
    return deadline

def main():
    began=time.monotonic()
    placeholder=sys.argv[1:]==['--continue-after-placeholder-fix']
    fixed_end=claim_placeholder_correction(OUT) if placeholder else None
    correction=sys.argv[1:]==['--continue-after-control-fix'] or placeholder
    if not placeholder:
        if correction:claim_startup_correction(OUT)
        else:claim_attempt(OUT)
    RUN.mkdir(mode=0o700)
    sock=RUN/'runtime.sock';settings=RUN/'settings.snapshot';report=RUN/'pilot.json'
    client=TARGET/'live-validation-pilot';service=TARGET/'v2-runtime-service'
    sources={}
    for p in [pathlib.Path(__file__),*pathlib.Path(__file__).parent.glob('src/*.rs'),ROOT/'versions/v2/contracts/manifests/live-validation-pilot.md']:
        sources[str(p.relative_to(ROOT))]=hashlib.sha256(p.read_bytes()).hexdigest()
    if correction:shutil.copyfile(OUT/'settings.snapshot',settings)
    else:
        prepared=subprocess.run([str(client),'prepare',str(settings)],capture_output=True,text=True,timeout=5,check=True)
        (OUT/'prepared.json').write_text(prepared.stdout)
    (OUT/'preregistration.json').write_text(json.dumps({'sources':sources,'head':subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True,timeout=5).strip(),'settings_sha256':hashlib.sha256(settings.read_bytes()).hexdigest(),'limits':{'observation_seconds':900,'absolute_seconds':960,'samples':920,'service_rss_bytes':512*1024*1024,'client_rss_bytes':64*1024*1024,'disk_bytes':MAX_DISK},'predictive_disposition':'INCONCLUSIVE','fixed_original_window_end_us':fixed_end},indent=2)+'\n')
    env=os.environ.copy();env.update(V2_RUNTIME_SOCKET=str(sock),V2_SETTINGS_PATH=str(settings),V2_DATASET_ROOT=str(RUN/'datasets'),V2_MARKET_LIVE='0')
    children=[];selector=selectors.DefaultSelector();buffers={};service_log=bytearray();client_log=bytearray();peaks={};reason='STARTUP';proc=None;observer=None
    try:
        proc=subprocess.Popen([str(service)],cwd=ROOT,env=env,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,start_new_session=True);children.append(proc)
        selector.register(proc.stdout,selectors.EVENT_READ,'service');buffers['service']=bytearray()
        while not sock.exists():
            if proc.poll() is not None:raise RuntimeError('SERVICE_STARTUP_EXIT')
            if time.monotonic()-began>30:raise RuntimeError('STARTUP_TIMEOUT')
            time.sleep(.05)
        observer=subprocess.Popen([str(client),'observe',str(sock),str(settings),str(report)]+(['--deadline-us',str(fixed_end)] if fixed_end else []),cwd=ROOT,env=env,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,start_new_session=True);children.append(observer)
        selector.register(observer.stdout,selectors.EVENT_READ,'client');buffers['client']=bytearray()
        while observer.poll() is None:
            for key,_ in selector.select(timeout=1):
                block=os.read(key.fileobj.fileno(),4096)
                if not block:selector.unregister(key.fileobj);continue
                if key.data=='service':
                    service_log.extend(block)
                    if len(service_log)>256*1024:raise RuntimeError('SERVICE_LOG_BUDGET')
                else:
                    client_log.extend(block)
                    if len(client_log)>64*1024:raise RuntimeError('CLIENT_LOG_BUDGET')
                    buffers['client'].extend(block)
                    if len(buffers['client'])>8192:raise RuntimeError('CLIENT_LOG_BUDGET')
                    while b'\n' in buffers['client']:
                        line,_,rest=buffers['client'].partition(b'\n');buffers['client']=bytearray(rest)
                        print(line.decode(errors='replace'),flush=True)
            if proc.poll() is not None:raise RuntimeError('SERVICE_EXIT')
            if time.monotonic()>work_deadline(began):raise RuntimeError('ABSOLUTE_TIME_BUDGET')
            rss=subprocess.run(['ps','-o','pid=,rss=','-p',f'{proc.pid},{observer.pid}'],capture_output=True,text=True,timeout=2)
            for row in rss.stdout.splitlines():
                pid,kib=map(int,row.split());name='service' if pid==proc.pid else 'client';size=kib*1024;peaks[name]=max(size,peaks.get(name,0))
                if size>(512 if name=='service' else 64)*1024*1024:raise RuntimeError('RSS_BUDGET_'+name.upper())
            files=list(RUN.rglob('*'));size=sum(p.stat().st_size for p in files if p.is_file())+len(service_log)
            if size>MAX_DISK:raise RuntimeError('DISK_BUDGET')
            if any(p.suffix=='.parquet' for p in files):raise RuntimeError('UNEXPECTED_RAW_RECORDING')
        observer.wait(timeout=2)
        if observer.returncode:raise RuntimeError('CLIENT_EXIT')
        reason=json.loads(report.read_text())['operational_outcome'] if report.exists() else 'MISSING_REPORT'
    except Exception as e:
        reason=str(e)[:128]
    finally:
        for p in reversed(children):retire(p)
        selector.close()
        if observer is not None and observer.stdout is not None:
            client_log.extend(observer.stdout.read(64*1024+1))
        if proc is not None and proc.stdout is not None:
            service_log.extend(proc.stdout.read(256*1024+1))
        (OUT/'client.log').write_bytes(client_log[:64*1024])
        (OUT/'service.log').write_bytes(service_log[:256*1024])
        if report.exists():(OUT/'observations.json').write_bytes(report.read_bytes())
        (OUT/'settings.snapshot').write_bytes(settings.read_bytes())
        result={'outcome':reason,'predictive_disposition':'INCONCLUSIVE','elapsed_seconds':time.monotonic()-began,'peak_rss_bytes':peaks,'runtime_directory':str(RUN),'children_stopped':all(p.poll() is not None for p in children),'returncodes':[p.returncode for p in children],'scope':'single operational pilot; no predictive comparison or admission'}
        (OUT/'run-result.json').write_text(json.dumps(result,indent=2)+'\n');print(json.dumps(result),flush=True)
    return 0

if __name__=='__main__':sys.exit(main())
