"""Two sequential real profile windows, fixed clock/resource limits, no retry."""
import hashlib,json,os,pathlib,selectors,shutil,signal,subprocess,time
from build import ROOT,BINS,OUT,size,verify_binding
SETTINGS=ROOT/'versions/v2/audits/evidence/live-validation-pilot-2026-12-04/settings.snapshot'
RUN=pathlib.Path('/tmp')/f'unicorm-latency-run-{os.getpid()}'

def retire(p):
    if p.poll() is not None:return
    try:os.killpg(p.pid,signal.SIGTERM)
    except ProcessLookupError:pass
    try:p.wait(timeout=3)
    except subprocess.TimeoutExpired:
        try:os.killpg(p.pid,signal.SIGKILL)
        except ProcessLookupError:pass
        p.wait(timeout=2)

def observe(profile):
    verify_binding()
    work=RUN/profile;work.mkdir(parents=True)
    settings=work/'settings.snapshot';shutil.copyfile(SETTINGS,settings)
    sock=work/'runtime.sock';report=work/'observations.json'
    began=time.monotonic();children=[];peaks={};cpu={};result='STARTUP'
    env=os.environ.copy();env.update(V2_RUNTIME_SOCKET=str(sock),V2_SETTINGS_PATH=str(settings),V2_DATASET_ROOT=str(work/'datasets'),V2_MARKET_LIVE='0')
    selector=selectors.DefaultSelector();logs={'service':bytearray(),'observer':bytearray()}
    try:
        service=subprocess.Popen([str(BINS/f'{profile}-v2-runtime-service')],cwd=ROOT,env=env,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,start_new_session=True)
        children.append(service);selector.register(service.stdout,selectors.EVENT_READ,'service')
        while not sock.exists():
            if service.poll() is not None:raise RuntimeError('SERVICE_STARTUP_EXIT')
            if time.monotonic()-began>30:raise RuntimeError('STARTUP_TIMEOUT')
            time.sleep(.05)
        observer=subprocess.Popen([str(BINS/'release-latency-profile-comparison'),'observe',str(sock),str(settings),str(report)],cwd=ROOT,env=env,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,start_new_session=True)
        children.append(observer);selector.register(observer.stdout,selectors.EVENT_READ,'observer')
        while observer.poll() is None:
            for key,_ in selector.select(timeout=1):
                block=os.read(key.fileobj.fileno(),4096)
                if not block:selector.unregister(key.fileobj);continue
                logs[key.data].extend(block)
                if len(logs[key.data])>256*1024:raise RuntimeError('LOG_LIMIT')
                if key.data=='observer':print(profile+': '+block.decode(errors='replace').strip(),flush=True)
            if service.poll() is not None:raise RuntimeError('SERVICE_EXIT')
            if time.monotonic()-began>155:raise RuntimeError('WORK_TIME_LIMIT')
            measured=subprocess.run(['ps','-o','pid=,rss=,%cpu=','-p',','.join(str(p.pid) for p in children)],capture_output=True,text=True,timeout=2)
            for row in measured.stdout.splitlines():
                pid,kib,percent=row.split();name='service' if int(pid)==service.pid else 'observer'
                peaks[name]=max(peaks.get(name,0),int(kib)*1024);cpu[name]=max(cpu.get(name,0),float(percent))
                if int(kib)*1024>(512 if name=='service' else 64)*1024**2:raise RuntimeError('RSS_LIMIT_'+name)
            if size(work)>2*1024**2 or size(OUT)>2*1024**2:raise RuntimeError('DISK_LIMIT')
            if any(work.rglob('*.parquet')):raise RuntimeError('UNEXPECTED_RECORDING')
        observer.wait(timeout=2)
        result=json.loads(report.read_bytes())['outcome'] if report.exists() else 'MISSING_REPORT'
        if observer.returncode and result=='COMPLETED':result='OBSERVER_EXIT'
    except Exception as e:result=str(e)[:128]
    finally:
        for p in reversed(children):retire(p)
        selector.close()
        for name,p in zip(['service','observer'],children):
            logs[name].extend(p.stdout.read(256*1024+1-len(logs[name])))
            (OUT/f'{profile}-{name}.log').write_bytes(logs[name][:256*1024])
        if report.exists():shutil.copyfile(report,OUT/f'{profile}-observations.json')
        same=settings.read_bytes()==SETTINGS.read_bytes()
        verify_binding()
        receipt={'profile':profile,'outcome':result,'elapsed_seconds':time.monotonic()-began,'peak_sampled_rss_bytes':peaks,'peak_sampled_ps_cpu_percent':cpu,'same_settings_bytes':same,'children_stopped':all(p.poll() is not None for p in children),'returncodes':[p.returncode for p in children]}
        (OUT/f'{profile}-run.json').write_text(json.dumps(receipt,indent=2)+'\n')
        shutil.rmtree(work)
        print(json.dumps(receipt),flush=True)
    return result

def main():
    verify_binding()
    OUT.mkdir(parents=True,exist_ok=True)
    with (OUT/'attempt-started.json').open('x') as f:
        json.dump({'one_attempt':True,'profiles':['debug','release'],'seconds_per_profile':120,'same_settings_sha256':hashlib.sha256(SETTINGS.read_bytes()).hexdigest(),'routing_untouched':True},f)
        f.flush();os.fsync(f.fileno())
    sources={str(p.relative_to(ROOT)):hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted((ROOT/'versions/v2/fixtures/latency-profile-comparison').rglob('*')) if p.is_file() and '__pycache__' not in str(p)}
    (OUT/'preregistration.json').write_text(json.dumps({'sources':sources,'head':subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True,timeout=5).strip(),'features':'roadmap-6-analysis','same_settings_sha256':hashlib.sha256(SETTINGS.read_bytes()).hexdigest(),'network_note':'unchanged operator VPN; no routing or clock adjustment'},indent=2)+'\n')
    try:
        for profile in ('debug','release'):
            completed=subprocess.run([str(BINS/f'{profile}-latency-profile-comparison'),'local',str(SETTINGS)],capture_output=True,text=True,timeout=10)
            if completed.returncode:raise RuntimeError(completed.stderr[:512])
            parsed=json.loads(completed.stdout)
            (OUT/f'{profile}-local.json').write_text(json.dumps(parsed,indent=2)+'\n')
        a=json.loads((OUT/'debug-local.json').read_text());b=json.loads((OUT/'release-local.json').read_text())
        if a['semantic']!=b['semantic']:raise RuntimeError('LOCAL_SEMANTIC_MISMATCH')
        for profile in ('debug','release'):
            outcome=observe(profile)
            # Preserve external failure instead of re-running a failed window.
            if outcome not in ('COMPLETED','SOURCE_UNAVAILABLE'):break
    finally:
        if RUN.exists():shutil.rmtree(RUN)
        (OUT/'cleanup.json').write_text(json.dumps({'owned_runtime_removed':not RUN.exists(),'predictive_disposition':'INCONCLUSIVE'},indent=2)+'\n')
if __name__=='__main__':
    def interrupted(signum, frame):raise KeyboardInterrupt('OPERATOR_INTERRUPTION')
    signal.signal(signal.SIGTERM,interrupted)
    signal.signal(signal.SIGINT,interrupted)
    main()
