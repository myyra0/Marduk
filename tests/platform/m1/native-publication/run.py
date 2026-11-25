"""Run the native publication witnesses on the real platform."""
import os
from pathlib import Path
import platform
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]


def run(*args, **kwargs):
    return subprocess.run(args, cwd=ROOT, check=True, **kwargs)


def main():
    if len(sys.argv) != 2:
        raise SystemExit("usage: run.py EXISTING_DISPOSABLE_SCRATCH_PARENT")
    scratch = Path(sys.argv[1]).resolve(strict=True)
    print("R03 environment", platform.uname(), scratch, flush=True)
    run("git", "rev-parse", "HEAD")
    run("rustc", "-Vv")
    if sys.platform.startswith("linux"):
        run("id")
        run("findmnt", "-T", str(scratch), "-o", "TARGET,SOURCE,FSTYPE,OPTIONS")
    elif sys.platform == "win32":
        run("whoami", "/all")
    else:
        raise SystemExit("R03 NOT RUN: unsupported host")
    env = dict(os.environ, MARDUK_R03_SCRATCH=str(scratch))
    run("cargo", "test", "--locked", "-p", "marduk-platform", "--test", "native_publication",
        "--", "--nocapture", "--test-threads=1", env=env)


if __name__ == "__main__":
    main()
