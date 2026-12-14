"""Finite offline builds. Delete only this diagnostic's own profile intermediates."""
import hashlib,json,os,pathlib,shutil,signal,subprocess,sys,time
ROOT=pathlib.Path(__file__).resolve().parents[4]
TARGET=pathlib.Path('/tmp/unicorm-latency-target')
BINS=pathlib.Path('/tmp/unicorm-latency-bins')
OUT=ROOT/'versions/v2/audits/evidence/latency-profile-comparison-2026-12-04'

def size(path):
    return sum(p.stat().st_size for p in path.rglob('*') if p.is_file()) if path.exists() else 0

def source_inventory():
    paths=list((ROOT/'versions/v2/crates').rglob('*.rs'))+list((ROOT/'versions/v2/crates').rglob('Cargo.toml'))
    for fixture in ('live-validation-pilot','latency-profile-comparison'):
        base=ROOT/'versions/v2/fixtures'/fixture
        paths+=list(base.rglob('*.rs'))+[base/'Cargo.toml',base/'Cargo.lock']
    paths += [ROOT/'versions/v2/Cargo.toml',ROOT/'versions/v2/Cargo.lock']
    return {str(p.relative_to(ROOT)):hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(paths)}

def verify_binding():
    binding=json.loads((OUT/'source-binding.json').read_text())
    if binding['sources']!=source_inventory():raise RuntimeError('SOURCE_CHANGED')
    for name,expected in binding['binary_sha256'].items():
        if hashlib.sha256((BINS/name).read_bytes()).hexdigest()!=expected:raise RuntimeError('BINARY_CHANGED')
    return binding

def main():
    global OUT
    profile=sys.argv[1]
    if profile not in ('debug','release'):raise ValueError('PROFILE')
    corrected=len(sys.argv)==3 and sys.argv[2]=='corrected'
    variant='release-fixed' if corrected else profile
    if corrected:
        if profile!='release':raise ValueError('CORRECTION_IS_RELEASE_ONLY')
        OUT=OUT/'corrected-release'
    BINS.mkdir(exist_ok=True);OUT.mkdir(parents=True,exist_ok=True)
    receipt=OUT/f'build-{profile}.json'
    if receipt.exists():raise FileExistsError('BUILD_ALREADY_RECORDED')
    env=os.environ.copy();env.update(SDKROOT='/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk',CARGO_TARGET_DIR=str(TARGET),CARGO_INCREMENTAL='0',CARGO_BUILD_JOBS='2',RUSTFLAGS='-C debuginfo=0')
    common=['cargo','build','--offline','--locked']+(['--release'] if profile=='release' else [])
    commands=[common+['--manifest-path','versions/v2/Cargo.toml','-p','v2-runtime-service','-p','v2-console','--features','roadmap-6-analysis'],common+['--manifest-path','versions/v2/fixtures/latency-profile-comparison/Cargo.toml']]
    if corrected:commands=commands[:1]
    sources=source_inventory()
    began=time.monotonic();peak=0;results=[]
    with (OUT/f'build-{profile}.log').open('wb') as log:
        for command in commands:
            proc=subprocess.Popen(command,cwd=ROOT,env=env,stdout=log,stderr=subprocess.STDOUT,start_new_session=True)
            try:
                while proc.poll() is None:
                    peak=max(peak,size(TARGET)+size(BINS))
                    if peak>1024**3:raise RuntimeError('BUILD_DISK_LIMIT')
                    if time.monotonic()-began>600:raise RuntimeError('BUILD_TIME_LIMIT')
                    if log.tell()>256*1024:raise RuntimeError('BUILD_LOG_LIMIT')
                    time.sleep(1)
                if proc.returncode:raise RuntimeError('BUILD_FAILED')
                results.append(proc.returncode)
            finally:
                if proc.poll() is None:
                    os.killpg(proc.pid,signal.SIGKILL);proc.wait(timeout=3)
        hashes={}
        if sources!=source_inventory():raise RuntimeError('SOURCE_CHANGED_DURING_BUILD')
        for name in (['v2-runtime-service'] if corrected else ['v2-runtime-service','latency-profile-comparison']):
            dest=BINS/f'{variant}-{name}'
            shutil.copy2(TARGET/profile/name,dest)
            hashes[dest.name]=hashlib.sha256(dest.read_bytes()).hexdigest()
        receipt.write_text(json.dumps({'profile':profile,'commands':commands,'sources':sources,'elapsed_seconds':time.monotonic()-began,'peak_observed_target_plus_bins_bytes':peak,'binary_sha256':hashes,'returncodes':results,'incremental':False,'jobs':2,'rustflags':env['RUSTFLAGS']},indent=2)+'\n')
    # Both live observations use one identical Release observer, copied above.
    shutil.rmtree(TARGET/profile)
    print(receipt.read_text(),flush=True)
if __name__=='__main__':main()
