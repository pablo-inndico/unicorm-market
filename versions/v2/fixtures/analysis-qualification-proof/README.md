# New analytical join proofs

This isolated fixture depends on the accepted analysis-tui-proof LIBRARY to
compile the actual native provider/lane/cache/attachment and its bounded native
fixture. Dependency tests never run. The product source and187 accepted package
pins are unchanged. See ../../contracts/analysis-qualification.md.

The accepted11 proofs are9 Rust cases and2 Python process-guard cases. Reuse their
source-bound receipts unless a changed source or new concrete question invalidates
them. Do not rebuild cleaned artifacts merely to repeat accepted tests.

For a future affected run, compile only this fixture offline using one owned
CARGO_TARGET_DIR and no incremental/debug artifacts. Separate compilation from
execution. Select only the changed test binary/cases. Run its executable through:

```text
python3 -B tools/bounded_run.py /absolute/path/to/compiled-test-binary --test-threads=1
```

The runner owns/kills its process group at10s and allows2s for draining/reaping.
Initial receipts used120s compile+test wrappers; the new runner subsequently
listed the compiled joined binary only, without replaying those accepted cases.
The guard's two fresh tests run with `python3 -B tools/watchdog_test.py`.

Ownership instrumentation needs a separate process and `--test-threads=1` so
unrelated concurrent tests do not contaminate the global requested-heap counter.
It reports caller-visible layout bytes, not RSS/stacks/allocator internals.
Latency's outer timer includes native advancement AND worker; observer timing
includes projection/encode/decode/validation. Dispatch age is injected fixture
time. No L1000, live-source, model-fit or statistical campaign is executed here.
