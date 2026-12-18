"""Build `sculta` with profile-guided optimisation (PGO), trained on real renders.

    python bench/shot/pgo.py [--cpu x86-64-v3] [--train SHOT.json FRAMES ...]

1. builds an instrumented `sculta` into target/pgo-gen,
2. renders bench/shot with it (and each --train shot, e.g. `--train intro.json 60,180,420`),
3. merges the profiles with `llvm-profdata` from the `llvm-tools` rustup component,
4. builds the optimised `sculta` into target/pgo/release.

The pixels are the same as a plain release build; only the speed changes. Needs
`rustup component add llvm-tools` once. Train on frames you will not measure, so a
speed-up is not just the profile remembering its own test.
Only the Python standard library is used.
"""
import argparse
import glob
import os
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
EXE = ".exe" if os.name == "nt" else ""


def profdata():
    """llvm-profdata from the active toolchain's llvm-tools component."""
    sysroot = subprocess.run(["rustc", "--print", "sysroot"], capture_output=True, text=True, check=True).stdout.strip()
    found = glob.glob(os.path.join(sysroot, "lib", "rustlib", "*", "bin", "llvm-profdata" + EXE))
    if not found:
        sys.exit("llvm-profdata not found: run `rustup component add llvm-tools` first")
    return found[0]


def build(target_dir, rustflags):
    env = dict(os.environ, RUSTFLAGS=" ".join(rustflags))
    subprocess.run(["cargo", "build", "--release", "-p", "sculta-cli", "--target-dir", target_dir],
                   cwd=REPO, env=env, check=True)
    return os.path.join(target_dir, "release", "sculta" + EXE)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--cpu", help="also pass -C target-cpu=CPU, e.g. x86-64-v3")
    ap.add_argument("--train", nargs=2, action="append", default=[], metavar=("SHOT", "FRAMES"),
                    help="also render these frames of this shot file while training")
    ap.add_argument("--threads", default="4")
    args = ap.parse_args()
    tool = profdata()
    target = os.path.join(REPO, "target")
    data = os.path.join(target, "pgo-data")
    shutil.rmtree(data, ignore_errors=True)
    os.makedirs(data)
    cpu = ["-Ctarget-cpu=" + args.cpu] if args.cpu else []

    gen = build(os.path.join(target, "pgo-gen"), ["-Cprofile-generate=" + data] + cpu)
    subprocess.run([sys.executable, os.path.join(HERE, "run.py"), "--sculta", gen, "--threads", args.threads], check=True)
    for i, (shot, frames) in enumerate(args.train):
        out = os.path.join(target, "pgo-train", f"t{i}_####.png")
        os.makedirs(os.path.dirname(out), exist_ok=True)
        subprocess.run([gen, "shot", shot, "-o", out, "--frames", frames, "--threads", args.threads], check=True)

    merged = os.path.join(target, "pgo.profdata")
    subprocess.run([tool, "merge", "-o", merged, data], check=True)
    shutil.rmtree(os.path.join(target, "pgo"), ignore_errors=True)  # cargo does not notice a new profile
    exe = build(os.path.join(target, "pgo"), ["-Cprofile-use=" + merged] + cpu)
    print("PGO build:", exe)


if __name__ == "__main__":
    main()
