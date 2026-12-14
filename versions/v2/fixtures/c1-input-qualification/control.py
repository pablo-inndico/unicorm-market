"""One operational native C1/maturity proof; no statistical-study retry or exchange client."""
import argparse,math,hashlib,importlib.util,json,os,pathlib,shutil,signal,subprocess,sys,time,zipfile
ROOT=pathlib.Path(__file__).resolve().parents[4]
spec=importlib.util.spec_from_file_location('native_control',pathlib.Path(__file__).parent.parent/'live-procedure-study/control.py')
native=importlib.util.module_from_spec(spec);spec.loader.exec_module(native)
BASE=ROOT/'versions/v2/.runtime/c1-input-proof'
def verify_proof(run,expected_fp):
    def require(ok):
        if not ok:raise RuntimeError('PROOF_RECEIPT_INVALID')
    study=run/'study';header=json.loads((study/'header.json').read_text())
    require(header['schema']=='c1-native-qualification-v2' and str(header['settings_fingerprint'])==str(expected_fp))
    require(header['horizon_us']==600_000_000 and not header['raw_archive'] and not header['predictive_admission'])
    terminal=None
    with (study/'labels.jsonl').open() as stream:
        for line in stream:
            r=json.loads(line)
            if r.get('type')=='terminal_label' and r.get('state','').startswith('Matured('):terminal=r;break
    require(terminal is not None)
    origin=None
    with (study/'origins.jsonl').open() as stream:
        for line in stream:
            r=json.loads(line)
            if r.get('type')=='native_origin' and r.get('index')==terminal['index']:origin=r;break
    require(origin is not None and origin['same_settings_arc'])
    require(len(origin['features'])==6 and all(isinstance(v,(float,int)) and math.isfinite(v) for v in origin['features']))
    require(origin['deadline_us']-origin['origin_us']==600_000_000 and terminal['deadline_us']==origin['deadline_us'])
    sources=origin['sources'];require(len(sources)==3 and {s['owner'] for s in sources}=={'Context','ExecutedFlow','Liquidity'})
    require(all(s['instrument']=='BTCUSDT' for s in sources))
    require(next(s for s in sources if s['owner']=='Context')['route']=='canonical-context-sampled-v2')
    proof=origin['sampled_proof'];require(proof['cadence_us']==5_000_000 and proof['series_epoch']>0)
    for key,window in [('fast',120_000_000),('slow',3_600_000_000)]:
        w=proof[key];require(w['window_us']==window and w['predecessor_known'] and w['contributions_observed'])
        require(isinstance(w['first_index'],int) and isinstance(w['last_index'],int) and 0<w['observations']<=w['last_index']-w['first_index']+1)
        require(w['predecessor_index'] is None or w['predecessor_index']<w['first_index'])
    require(proof['fast']['last_index']==proof['slow']['last_index'])
    selection=origin['selection'];metrics=selection['metrics'];require(len(metrics)==6 and all(m['reason']=='None' and m['scope'] and m['source'] for m in metrics))
    pair=selection['pair'];require(pair['window_us']==0)
    previous=pair['previous'];current=pair['current'];require(previous is not None and previous['valid'] and current['valid'])
    require(previous['owner']==current['owner']=='Liquidity' and previous['instrument']==current['instrument']=='BTCUSDT')
    require(previous['route']==current['route'] and previous['generation']==current['generation'] and previous['sequence']<current['sequence'])
    require(metrics[5]['scope']['previous_sequence']==previous['sequence'])
    first=origin['reference'];last=terminal['endpoint'];require(first['observed_at_us']==origin['origin_us'])
    for p in [first,last]:
        require(p['midpoint']>0 and math.isfinite(p['midpoint']))
        require(p['event_at_us']<=p['calculated_at_us'] and p['received_at_us']<=p['calculated_at_us']<=p['published_at_us']<=p['observed_at_us'])
    require(last['generation']==first['generation'] and last['sequence']>=first['sequence'])
    require(last['observed_at_us']<=origin['deadline_us'] and last['published_at_us']<=origin['deadline_us'])
    require(0<=origin['deadline_us']-last['received_at_us']<=5_000_000)
    y=10000*(last['midpoint']/first['midpoint']-1)
    require(math.isfinite(terminal['return_bps']) and abs(y-terminal['return_bps'])<=1e-8)
    return {'index':origin['index'],'origin_us':origin['origin_us'],'deadline_us':origin['deadline_us'],
        'endpoint_observed_us':last['observed_at_us'],'origin_midpoint':first['midpoint'],'endpoint_midpoint':last['midpoint'],
        'return_bps':terminal['return_bps'],'same_settings_fingerprint':expected_fp,'predictive_admission':False}

def supervise(run):
    config=json.loads((run/'run.json').read_text());sock=pathlib.Path(config['socket']);study=run/'study'
    started=time.monotonic();service=None;enabled=False;reason='STARTUP';status=None;peaks={};last=None
    def interrupted(signum,frame):raise RuntimeError('SUPERVISOR_INTERRUPTED')
    signal.signal(signal.SIGTERM,interrupted);signal.signal(signal.SIGINT,interrupted)
    env=os.environ.copy()
    env.pop('V2_LIVE_STUDY_DIR',None)
    env.update(V2_RUNTIME_SOCKET=str(sock),V2_SETTINGS_PATH=str(run/'settings.snapshot'),
        V2_DATASET_PATH=str(run/'datasets'),V2_MARKET_LIVE='0',V2_EVIDENCE_RESOURCE_POLICY='active-window-v1',
        V2_C1_QUALIFICATION_DIR=str(study),V2_LIVE_STUDY_START_US=str(config['start_us']))
    try:
        with (run/'service.log').open('wb') as log:
            service=subprocess.Popen([str(run/'v2-runtime-service')],cwd=ROOT,env=env,stdout=log,stderr=subprocess.STDOUT,start_new_session=True)
            native.atomic(run/'pids.json',{'supervisor':os.getpid(),'service':service.pid})
            while not sock.exists():
                if service.poll() is not None:raise RuntimeError('SERVICE_STARTUP_EXIT')
                if time.monotonic()-started>30:raise RuntimeError('STARTUP_TIMEOUT')
                time.sleep(.05)
            for command in ['APPLY','MARKET_TOGGLE','OPEN']:
                native.request(sock,command)
                if command=='MARKET_TOGGLE':enabled=True
            while True:
                if service.poll() is not None:raise RuntimeError('SERVICE_EXIT')
                if (run/'stop-requested').exists():reason='OPERATOR_INTERRUPTION';break
                if time.monotonic()-started>85*60+30:reason='ABSOLUTE_QUALIFICATION_LIMIT';break
                if (study/'worker-error.txt').exists():raise RuntimeError((study/'worker-error.txt').read_text()[:512])
                ps=subprocess.run(['ps','-o','pid=,rss=','-p',f'{os.getpid()},{service.pid}'],capture_output=True,text=True,check=True,timeout=2)
                for line in ps.stdout.splitlines():
                    pid,kib=map(int,line.split());name='service' if pid==service.pid else 'supervisor';size=kib*1024
                    peaks[name]=max(peaks.get(name,0),size)
                    if size>(512 if name=='service' else 64)*1024**2:raise RuntimeError('RSS_LIMIT_'+name)
                if native.payload_size(run)>4*1024**2:raise RuntimeError('PAYLOAD_LIMIT')
                if (run/'sources.zip').stat().st_size>4*1024**2:raise RuntimeError('SOURCE_LIMIT')
                if (run/'service.log').stat().st_size>256*1024:raise RuntimeError('LOG_LIMIT')
                if any((run/'datasets').rglob('*.parquet')):raise RuntimeError('UNEXPECTED_RAW_RECORDING')
                if hashlib.sha256((run/'settings.snapshot').read_bytes()).hexdigest()!=config['settings_sha256']:raise RuntimeError('SETTINGS_CHANGED')
                if (study/'status.json').exists():
                    status=json.loads((study/'status.json').read_text());age=time.time_ns()//1000-status['assessed_at_us']
                    if not 0<=age<=30_000_000:raise RuntimeError('NATIVE_HEARTBEAT_EXPIRED')
                    if str(status['settings_fingerprint'])!=config['settings_fingerprint']:raise RuntimeError('SETTINGS_IDENTITY')
                    native.atomic(run/'monitor.json',{'elapsed_seconds':round(time.monotonic()-started),'native':status,'sampled_rss_peaks':peaks})
                    key=(status['state'],status['c1_eligible']>0,status['mature']>0)
                    if key!=last:
                        print(json.dumps({'elapsed_seconds':round(time.monotonic()-started),'state':status['state'],
                            'c1':status['c1_eligible'],'mature':status['mature']}),flush=True);last=key
                    if status['terminal']:
                        reason=status['state']
                        if reason=='PROOF_PASSED':native.atomic(run/'verified-proof.json',verify_proof(run,config['settings_fingerprint']))
                        break
                elif time.monotonic()-started>30:raise RuntimeError('MISSING_NATIVE_STATUS')
                time.sleep(1)
    except Exception as e:reason=str(e)[:512]
    finally:
        if enabled:
            for command in ['CLOSE','MARKET_TOGGLE']:
                try:native.request(sock,command)
                except Exception:pass
        if service is not None:native.retire(service)
        native.interruption_receipt(run,reason)
        result={'outcome':reason,'elapsed_seconds':time.monotonic()-started,'last_native_status':status,
            'peak_sampled_rss_bytes':peaks,'service_stopped':service is None or service.poll() is not None,
            'same_settings_bytes':hashlib.sha256((run/'settings.snapshot').read_bytes()).hexdigest()==config['settings_sha256'],
            'predictive_admission':False,'raw_archive':False,'no_automatic_retry':True}
        native.atomic(run/'result.json',result);print(json.dumps(result),flush=True)
        for p in [run/'v2-runtime-service',sock]:
            if p.exists():p.unlink()
def main():
    parser=argparse.ArgumentParser();parser.add_argument('action',choices=['start','supervise','status','stop']);parser.add_argument('--binary');parser.add_argument('--run');args=parser.parse_args()
    if args.action=='start':
        if not args.binary:raise ValueError('BINARY_REQUIRED')
        if BASE.exists() and any(not (p/'result.json').exists() for p in BASE.iterdir() if p.is_dir()):raise RuntimeError('EXISTING_UNFINISHED_QUALIFICATION')
        stamp=time.time_ns();run=BASE/str(stamp);run.mkdir(parents=True,mode=0o700)
        shutil.copyfile(native.SETTINGS,run/'settings.snapshot');os.chmod(run/'settings.snapshot',0o600)
        shutil.copyfile(args.binary,run/'v2-runtime-service');os.chmod(run/'v2-runtime-service',0o700)
        sources=native.source_inventory()
        for p in [pathlib.Path(__file__),ROOT/'versions/v2/contracts/manifests/c1-input-repair.md']:
            sources[str(p.relative_to(ROOT))]=hashlib.sha256(p.read_bytes()).hexdigest()
        with zipfile.ZipFile(run/'sources.zip','w',compression=zipfile.ZIP_DEFLATED) as archive:
            for name in sources:archive.write(ROOT/name,name)
        if (run/'sources.zip').stat().st_size>4*1024**2:raise RuntimeError('SOURCE_LIMIT')
        with zipfile.ZipFile(run/'sources.zip') as archive:
            for name,digest in sources.items():
                if hashlib.sha256(archive.read(name)).hexdigest()!=digest:raise RuntimeError('SOURCE_CHANGED_BEFORE_START')
        config={'schema':'c1-operational-proof-v2','start_us':time.time_ns()//1000,'socket':f'/tmp/unicorm-c1-{stamp}.sock',
            'source_sha256':sources,'settings_sha256':hashlib.sha256((run/'settings.snapshot').read_bytes()).hexdigest(),
            'settings_fingerprint':(run/'settings.snapshot').read_text().split('|')[3],
            'binary_sha256':hashlib.sha256((run/'v2-runtime-service').read_bytes()).hexdigest(),
            'source_zip_sha256':hashlib.sha256((run/'sources.zip').read_bytes()).hexdigest(),
            'limits':{'seconds':85*60,'payload_bytes':4*1024**2,'source_bytes':4*1024**2,'service_rss':512*1024**2,'supervisor_rss':64*1024**2}}
        native.atomic(run/'run.json',config)
        with (run/'supervisor.log').open('wb') as log:
            child=subprocess.Popen([sys.executable,__file__,'supervise','--run',str(run)],cwd=ROOT,stdout=log,stderr=subprocess.STDOUT,start_new_session=True)
        print(json.dumps({'run':str(run),'supervisor_pid':child.pid}),flush=True)
    else:
        if not args.run:raise ValueError('RUN_REQUIRED')
        run=pathlib.Path(args.run).resolve()
        if run.parent!=BASE.resolve() or not (run/'run.json').exists():raise ValueError('UNOWNED_RUN')
        if args.action=='supervise':supervise(run)
        elif args.action=='stop':(run/'stop-requested').write_text('operator interruption\n')
        else:
            p=run/'result.json'
            if not p.exists():p=run/'study/status.json'
            if p.exists():print(p.read_text())
if __name__=='__main__':main()
