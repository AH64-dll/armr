"""Verify unscaled owned NativeActivity *content* captures (binary PPM). Never launches or drives an app."""
import argparse
import hashlib
from pathlib import Path
import re
import sys

# Fixture acceptance uses raw, unscaled, RGB8 desktop captures of the content area.
# These limits avoid reading unbounded inputs, even when processing incorrect captures.
MAX_WIDTH = MAX_HEIGHT = 4096
MAX_BYTES = 3 * MAX_WIDTH * MAX_HEIGHT
HEADER = re.compile(rb"P6[ \t\r\n]+(\d{1,4})[ \t\r\n]+(\d{1,4})[ \t\r\n]+255(?:\r\n|[ \n\t\r])")
BLUE = bytes((22, 84, 151))
ORANGE = bytes((201, 85, 38))
YELLOW = bytes((245, 226, 74))
PURPLE = bytes((199, 52, 160))
PHASES = (("initial", BLUE), ("after_up", ORANGE), ("restored", ORANGE),
          ("after_second_up", BLUE))


def validate(path, field):
    if path.stat().st_size > MAX_BYTES + 96:
        raise ValueError("capture exceeds 4096x4096 RGB8 budget")
    with path.open("rb") as f:
        h = f.read(96)
        m = HEADER.match(h)
        if not m:
            raise ValueError("expected binary PPM P6, maxval 255; no comments")
        width, height = map(int, m.groups())
        if not 2 <= width <= MAX_WIDTH or not 2 <= height <= MAX_HEIGHT:
            raise ValueError("invalid dimensions")
        f.seek(m.end())
        # Use top-down rows. Android/GL bottom-left frame readback must be normalized
        # exactly once by its capture path; accepting both orientations would mask errors.
        cw, ch = (width + 3) // 4, (height + 3) // 4
        rows = (YELLOW * cw + field * (width - cw),
                field * width, field * (width - cw) + PURPLE * cw)
        sha = hashlib.sha256()
        for y in range(height):
            row = f.read(width * 3)
            if len(row) != width * 3:
                raise ValueError("truncated frame")
            expected = rows[0 if y < ch else 2 if y >= height - ch else 1]
            if row != expected:
                idx = next(i for i, (x, e) in enumerate(zip(row, expected)) if x != e)
                raise ValueError(f"pixel ({idx//3},{y}) channel {idx%3}: expected {expected[idx]}, got {row[idx]}")
            sha.update(row)
        if f.read(1):
            raise ValueError("trailing bytes in PPM")
        return width, height, sha.hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name, _ in PHASES:
        parser.add_argument("--" + name.replace("_", "-"), dest=name, type=Path, required=True)
    args = parser.parse_args()
    for name, field in PHASES:
        try:
            w,h,digest = validate(getattr(args,name), field)
        except (OSError, ValueError) as e:
            sys.exit(f"{name}: {e}")
        print(f"{name} {w}x{h} RGB-SHA256 {digest}")
    print("PASS: exact pixels for these four supplied frames only; capture provenance, input, "
          "real launch, lifecycle, device and Stop require independent evidence.")


if __name__ == "__main__":
    main()
