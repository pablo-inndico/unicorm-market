"""The ONE preregistered conditional Release observation, no baseline rerun."""
import hashlib,json,os,pathlib,shutil,signal
import build,supervise

def main():
    out=build.OUT/'corrected-release'
    build.OUT=out;supervise.OUT=out
    supervise.RUN=pathlib.Path('/tmp')/f'unicorm-latency-corrected-{os.getpid()}'
    compiled=json.loads((out/'build-release.json').read_text())
    if compiled['sources']!=build.source_inventory():raise RuntimeError('SOURCE_CHANGED_SINCE_BUILD')
    hashes=dict(compiled['binary_sha256'])
    hashes['release-latency-profile-comparison']=hashlib.sha256((build.BINS/'release-latency-profile-comparison').read_bytes()).hexdigest()
    binding={'sources':compiled['sources'],'binary_sha256':hashes,'binding_stage':'build-before/after and pre-capture','same_observer_as_baselines':True}
    with (out/'source-binding.json').open('x') as f:json.dump(binding,f,indent=2)
    build.verify_binding()
    with (out/'attempt-started.json').open('x') as f:
        json.dump({'one_conditional_attempt':True,'seconds':120,'same_settings_sha256':hashlib.sha256(supervise.SETTINGS.read_bytes()).hexdigest(),'runner_sha256':hashlib.sha256(pathlib.Path(__file__).read_bytes()).hexdigest(),'supervisor_sha256':hashlib.sha256(pathlib.Path(supervise.__file__).read_bytes()).hexdigest(),'routing_untouched':True},f)
        f.flush();os.fsync(f.fileno())
    try:supervise.observe('release-fixed')
    finally:
        if supervise.RUN.exists():shutil.rmtree(supervise.RUN)
        (out/'cleanup.json').write_text(json.dumps({'owned_runtime_removed':not supervise.RUN.exists(),'no_more_capture_authorized':True,'predictive_disposition':'INCONCLUSIVE'},indent=2)+'\n')
if __name__=='__main__':
    def interrupted(signum,frame):raise KeyboardInterrupt('OPERATOR_INTERRUPTION')
    signal.signal(signal.SIGTERM,interrupted);signal.signal(signal.SIGINT,interrupted)
    main()
