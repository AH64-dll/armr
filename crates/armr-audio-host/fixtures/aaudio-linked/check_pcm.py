#!/usr/bin/env python3
"""Run only the repository's linked ARM64 fixture on a private Linux ALSA FIFO."""
import argparse
import os
from pathlib import Path
import select
import struct
import subprocess
import tempfile
import threading

def check(smoke, plugin, fixture):
    with tempfile.TemporaryDirectory() as work:
        fifo = Path(work) / "pcm.fifo"
        config = Path(work) / "asound.conf"
        os.mkfifo(fifo)
        config.write_text('</usr/share/alsa/alsa.conf>\n'
            f'pcm.!default {{ type file slave.pcm "null" file "{fifo}" format "raw" }}\n')
        fd = os.open(fifo, os.O_RDWR | os.O_NONBLOCK)
        stop = threading.Event()
        result = []
        def capture():
            count = errors = 0
            tail = b''
            while True:
                if not select.select([fd], [], [], 0.02)[0]:
                    if stop.is_set():
                        break
                    continue
                block = tail + os.read(fd, 65536)
                size = len(block) // 8 * 8
                payload, tail = block[:size], block[size:]
                if payload.count(0) != size:
                    for sample in struct.iter_unpack('<ff', payload):
                        if sample == (-0.25, 0.75):
                            count += 1
                        elif sample != (0., 0.):
                            errors += 1
            result.append((count, errors, len(tail)))
        reader = threading.Thread(target=capture)
        reader.start()
        try:
            env = dict(os.environ, ALSA_CONFIG_PATH=str(config),
                       ARMR_AUDIO="1", ARMR_AUDIO_HOST_LIBRARY=str(plugin.resolve()),
                       ARMR_SMOKE_OWNED_AAUDIO_FIXTURE=str(fixture.resolve()))
            run = subprocess.run([str(smoke.resolve())], env=env, timeout=30,
                                 stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        finally:
            stop.set()
            reader.join()
            os.close(fd)
        if run.returncode or "ARMR_LINKED_AAUDIO=pass" not in run.stdout:
            raise RuntimeError(run.stdout)
        if result != [(256, 0, 0)]:
            raise RuntimeError(f"wrong marker count/unexpected frames/trailing bytes: {result}")
        print("PASS: all 256 owned stereo PCM markers reached virtual ALSA exactly once")

if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("smoke", "plugin", "fixture"):
        p.add_argument(name, type=Path)
    check(**vars(p.parse_args()))
