#!/usr/bin/env bash
# Explicit bounded local validation of the NEW book attachment only.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
python3 - "$root" <<'PY'
import os, pathlib, subprocess, sys, tempfile, time
root = pathlib.Path(sys.argv[1])
env = dict(os.environ, CARGO_INCREMENTAL='0', RUSTFLAGS='-C debuginfo=0')
sdk = pathlib.Path('/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk')
if sdk.is_dir() and not pathlib.Path(env.get('SDKROOT', '/nonexistent')).is_dir():
    env.update(SDKROOT=str(sdk), DEVELOPER_DIR='/Library/Developer/CommandLineTools')
commands = [
 ['cargo','test','--offline','--manifest-path','versions/v2/Cargo.toml','-p','v2-analysis-contracts','--features','operator-wire','--test','book_wire'],
 ['cargo','test','--offline','--manifest-path','versions/v2/Cargo.toml','-p','v2-market-analysis','--test','book_selection','--test','attachment_memory'],
 ['cargo','test','--offline','--manifest-path','versions/v2/Cargo.toml','-p','v2-console','--features','roadmap-6-analysis','book_attachment'],
 ['cargo','test','--offline','--manifest-path','versions/v2/fixtures/book-attachment-proof/Cargo.toml'],
]
started=time.monotonic()
with tempfile.TemporaryDirectory(prefix='unicorm-book-check-') as target:
    env['CARGO_TARGET_DIR']=target
    for command in commands:
        remaining=600-(time.monotonic()-started)
        if remaining<=0: raise SystemExit('600s build/test budget reached; no retry')
        subprocess.run(command,cwd=root,env=env,check=True,timeout=remaining)
        size=int(subprocess.check_output(['du','-sk',target]).split()[0])*1024
        if size>1024**3: raise SystemExit('1GiB owned artifact budget reached; no retry')
print('New attachment checks complete; owned build artifacts removed.')
PY
