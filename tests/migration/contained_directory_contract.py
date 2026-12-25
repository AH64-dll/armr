"""Independent Linux actual filesystem control suite for the scoped retained-root API."""
import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT=Path(__file__).resolve().parents[2]


def main(checkout):
    if not sys.platform.startswith("linux"):
        sys.exit("Linux actual retained-root oracle only")
    with tempfile.TemporaryDirectory(prefix="armr-directory-qa-") as t:
        d=Path(t)
        (d/"root").mkdir(mode=0o700)
        (d/"outside").mkdir(mode=0o700)
        (d/"outside/keep").write_bytes(b"outside sentinel")
        manifest=('[package]\nname="contained-directory-qa"\nversion="0.0.0"\nedition="2021"\n'
                  'publish=false\n[workspace]\n[dependencies]\narmr-platform={path="'
                  +(checkout/"crates/armr-platform").as_posix()+'"}\n')
        (d/"Cargo.toml").write_text(manifest)
        (d/"src").mkdir()
        (d/"src/main.rs").write_bytes((ROOT/"tests/migration/refsrc/contained_directory_oracle.rs").read_bytes())
        subprocess.run(["cargo","run","--quiet","--offline","--manifest-path",str(d/"Cargo.toml"),
                        "--",str(d/"root")], check=True,timeout=120)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--checkout", type=Path, default=ROOT)
    main(p.parse_args().checkout.resolve())
