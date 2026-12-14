import os,subprocess,json,sys,pathlib,time
name=sys.argv[1];phase=sys.argv[2];red='--red' in sys.argv[3:]
env=os.environ.copy();env.update(SDKROOT='/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk',DEVELOPER_DIR='/Library/Developer/CommandLineTools',CARGO_TARGET_DIR='/tmp/unicorm-adaptive-target',CARGO_INCREMENTAL='0',RUSTFLAGS='-C debuginfo=0')
args=['cargo','test','--manifest-path','versions/v2/fixtures/adaptive-model-proof/Cargo.toml','--locked','--offline','--test',name,'--no-run','--message-format=json'];start=time.monotonic()
r=subprocess.run(args,env=env,text=True,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=600);logs=[];bins=[]
for line in r.stdout.splitlines():
 try:d=json.loads(line)
 except ValueError:logs.append(line);continue
 if d.get('reason')=='compiler-message':logs.append(d['message'].get('rendered',''))
 if d.get('reason')=='compiler-artifact' and d.get('executable'):bins.append(d['executable'])
compile_receipt={'args':args,'returncode':r.returncode,'wall_seconds':time.monotonic()-start,'diagnostics':logs,'binaries':bins}
pathlib.Path('/tmp/unicorm-adaptive-'+phase+'-compile.json').write_text(json.dumps(compile_receipt,indent=2)+'\n')
if r.returncode:
 print('\n'.join(logs)[-5000:]);sys.exit(0 if red else r.returncode)
if red:raise SystemExit('Expected missing proof/module RED did not occur')
r=subprocess.run(['python3','versions/v2/fixtures/analysis-qualification-proof/tools/bounded_run.py',bins[-1],*[x for x in sys.argv[3:] if x!='--red'],'--test-threads=1'],text=True,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=15)
pathlib.Path('/tmp/unicorm-adaptive-'+phase+'.log').write_text(r.stdout);print(r.stdout);sys.exit(r.returncode)
