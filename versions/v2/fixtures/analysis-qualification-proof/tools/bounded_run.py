"""Run one owned fixture binary under a process-group deadline after compilation."""
import json
import os
import signal
import subprocess
import sys
import time


def run_owned(argv, timeout_s=10.0):
    if not 0 < timeout_s <= 10.0:
        raise ValueError("fixture execution deadline must be within ten seconds")
    start = time.monotonic_ns()
    child = subprocess.Popen(
        argv,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        start_new_session=True,
    )
    timed_out = False
    try:
        output, _ = child.communicate(timeout=timeout_s)
    except subprocess.TimeoutExpired:
        timed_out = True
        try:
            os.killpg(child.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        output, _ = child.communicate(timeout=2.0)
    return {
        "returncode": child.returncode,
        "timed_out": timed_out,
        "parent_timeout_us": int(timeout_s * 1_000_000),
        "elapsed_us": (time.monotonic_ns() - start) // 1_000,
        "output": output.decode(errors="replace"),
    }


if __name__ == "__main__":
    result = run_owned(sys.argv[1:])
    print(json.dumps(result, indent=2))
    sys.exit(124 if result["timed_out"] else result["returncode"])
