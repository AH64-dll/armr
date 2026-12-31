#!/usr/bin/env python3
"""Run only the repository's linked ARM64 fixture on a private Linux ALSA FIFO."""
import argparse
import math
import os
from pathlib import Path
import select
import struct
import subprocess
import tempfile
import threading

def check(smoke, plugin, fixture=None, wave=False, loop=False, uri=False, events=False, pan=False, ogg=False, positions=False, mp3=False):
    if positions and (ogg or mp3 or loop or pan):
        raise ValueError("exercise positional events independently of Ogg/loop/pan markers")
    if positions:
        events = True
    if (ogg or mp3) and (loop or pan or (ogg and mp3)):
        raise ValueError("exercise one compressed codec separately from loop/pan comparisons")
    uri = uri or ogg or mp3 or positions
    wave = wave or loop or uri or events or pan
    if not wave and fixture is None:
        raise ValueError("the AAudio mode requires its compiled guest fixture")
    with tempfile.TemporaryDirectory() as work:
        fifo = Path(work) / "pcm.fifo"
        config = Path(work) / "asound.conf"
        os.mkfifo(fifo)
        config.write_text('</usr/share/alsa/alsa.conf>\n'
            f'pcm.!default {{ type file slave.pcm "null" file "{fifo}" format "raw" }}\n')
        fd = os.open(fifo, os.O_RDWR | os.O_NONBLOCK)
        stop = threading.Event()
        result = []
        root = Path(work) / "assets"
        if wave:
            import wave as wav
            import io
            root.mkdir()
            def riff(channels, rate, pcm):
                stream = io.BytesIO()
                with wav.open(stream, "wb") as f:
                    f.setparams((channels, 2, rate, 0, "NONE", "not compressed"))
                    f.writeframes(pcm)
                return stream.getvalue()
            stereo = riff(2, 44100, struct.pack("<hh", -4096, 8192) * 2205 +
                          struct.pack("<hh", 20480, -12288) * 2205)
            mono = riff(1, 22050, struct.pack("<h", 16384) * 2205)
            (root / "clip.container").write_bytes(b"prefix!" + stereo + bytes(range(28)) + mono + b"tail")
            if uri:
                (root / "mono cue.wav").write_bytes(mono)
            if positions:
                (root / "position cue.wav").write_bytes(riff(1,44100,struct.pack("<h",8192)*15435))
            if ogg:
                # Owned non-musical marker signal with two constant PCM levels.
                # libvorbisfile and FFmpeg are independent decoder paths.
                source = struct.pack("<h", 12000) * 2205 + struct.pack("<h", 4000) * 2205
                target = root / "mono cue.ogg"
                subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "s16le", "-ar", "44100",
                    "-ac", "1", "-i", "pipe:0", "-c:a", "libvorbis", "-q:a", "5", str(target)],
                    input=source, check=True)
                (root / "clip.ogg.container").write_bytes(b"prefix!" + target.read_bytes() + b"tail")
                decoded = subprocess.run(["ffmpeg", "-v", "error", "-i", str(target), "-f", "s16le", "pipe:1"],
                    capture_output=True, check=True).stdout
                reference = [(v / 32768., v / 32768.) for (v,) in struct.iter_unpack("<h", decoded)]
                if not 4282 <= len(reference) <= 4410:
                    raise RuntimeError(f"unexpected independent decoder length: {len(reference)}")
                # FFmpeg may omit the final short Vorbis padding window.
                # The host decoder reports exactly 4410 source frames. Compare
                # that last plateau approximately, all other samples to 1 LSB.
                tail = 4410 - len(reference)
                ogg_values = reference + [(4000/32768.,4000/32768.)]*tail
                ogg_tolerance = [1/32768.] * len(reference) + [0.02] * tail
            if mp3:
                # Owned stereo step markers, not music. FFmpeg's decoder is
                # independent of the Rust MP3 decoder in the production path.
                source = (struct.pack("<hh", -10000, 16000) * 2205 +
                          struct.pack("<hh", 18000, -7000) * 2205)
                target = root / "stereo cue.mp3"
                subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "s16le", "-ar", "44100",
                    "-ac", "2", "-i", "pipe:0", "-c:a", "libmp3lame", "-q:a", "2", str(target)],
                    input=source, check=True)
                (root / "clip.mp3.container").write_bytes(b"prefix!" + target.read_bytes() + b"tail")
                decoded = subprocess.run(["ffmpeg", "-v", "error", "-i", str(target),
                    "-f", "s16le", "pipe:1"], capture_output=True, check=True).stdout
                mp3_values = [(a / 32768., b / 32768.) for a,b in struct.iter_unpack("<hh", decoded)]
                if len(mp3_values) != 4410 or (0.,0.) in mp3_values:
                    raise RuntimeError(f"unexpected independent MP3 marker length/silence: {len(mp3_values)}")
        markers = [((-0.25, 0.75),256)]
        mono_marker=(0.5, 0.) if pan else (0.5, 0.5)
        if wave:
            markers += [((0.3125 if pan else 0.625, -0.375),2205), ((-0.125, 0.25),2205),
                        ((0.625, -0.375),2205), (mono_marker,4410),
                        ((0.3125, -0.625),441)]
        else:
            markers += [((0.25,0.125),64),((0.25,0.25),64),((0.25,0.375),64)]
        expected = [sample for sample, count in markers for _ in range(count)]
        tolerance = [0.] * len(expected)
        if positions:
            expected = expected[:-441] + [(0.25,0.25)] * (15435 + 6615) + expected[-441:]
            tolerance = [0.] * len(expected)
        if ogg:
            prefix=256 + 3*2205
            expected = expected[:prefix] + (ogg_values[2205:] + ogg_values)*2 + expected[-441:]
            tolerance = [0.]*prefix + (ogg_tolerance[2205:] + ogg_tolerance)*2 + [0.]*441
        if mp3:
            prefix=256 + 3*2205
            expected = expected[:prefix] + (mp3_values[2205:] + mp3_values)*2 + expected[-441:]
            # One quantization LSB plus one for independent floating synthesis.
            tolerance = [0.]*prefix + [2/32768.]*13230 + [0.]*441
        def capture():
            count = errors = 0
            extra = 0
            in_loop = loop
            loop_start = 256 + 2205 + 4410 # before the mono second file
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
                        if sample != (0., 0.):
                            if in_loop and count >= loop_start:
                                if sample == mono_marker:
                                    in_loop = False
                                    if extra < 2 * 4410 or extra % 4410:
                                        errors += 1
                                else:
                                    target = (-0.125, 0.25) if extra % 4410 < 2205 else (0.625, -0.375)
                                    errors += sample != target
                                    extra += 1
                                    count += 1
                                    continue
                            pos=count-extra
                            if pos >= len(expected) or any(not math.isfinite(a) or abs(a-b)>tolerance[pos] for a,b in zip(sample, expected[pos])):
                                errors += 1
                            count += 1
            result.append((count-extra, errors, len(tail), extra))
        reader = threading.Thread(target=capture)
        reader.start()
        try:
            env = dict(os.environ, ALSA_CONFIG_PATH=str(config),
                       ARMR_AUDIO="1", ARMR_AUDIO_HOST_LIBRARY=str(plugin.resolve()))
            if loop:
                env["ARMR_SMOKE_OWNED_WAVE_LOOP"] = "1"
            else:
                env.pop("ARMR_SMOKE_OWNED_WAVE_LOOP",None)
            if positions:
                env["ARMR_SMOKE_OWNED_WAVE_POSITIONS"] = "1"
            else:
                env.pop("ARMR_SMOKE_OWNED_WAVE_POSITIONS", None)
            if ogg:
                env["ARMR_SMOKE_OWNED_WAVE_OGG"] = "1"
            else:
                env.pop("ARMR_SMOKE_OWNED_WAVE_OGG", None)
            if mp3:
                env["ARMR_SMOKE_OWNED_WAVE_MP3"] = "1"
            else:
                env.pop("ARMR_SMOKE_OWNED_WAVE_MP3", None)
            if pan:
                env["ARMR_SMOKE_OWNED_WAVE_PAN"] = "1"
            else:
                env.pop("ARMR_SMOKE_OWNED_WAVE_PAN", None)
            if events:
                env["ARMR_SMOKE_OWNED_WAVE_EVENTS"] = "1"
            else:
                env.pop("ARMR_SMOKE_OWNED_WAVE_EVENTS", None)
            if uri:
                env["ARMR_SMOKE_OWNED_WAVE_URI"] = "1"
            else:
                env.pop("ARMR_SMOKE_OWNED_WAVE_URI", None)
            if wave:
                env.pop("ARMR_SMOKE_OWNED_AAUDIO_FIXTURE", None)
                env.update(ARMR_SMOKE_OWNED_WAVE_ROOT=str(root), ARMR_REQUIRE_AAUDIO_OUTPUT="1")
            else:
                env["ARMR_SMOKE_OWNED_AAUDIO_FIXTURE"] = str(fixture.resolve())
            run = subprocess.run([str(smoke.resolve())], env=env, timeout=30,
                                 stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        finally:
            stop.set()
            reader.join()
            os.close(fd)
        tag = "ARMR_OPENSL_FD_WAVE=pass" if wave else "ARMR_LINKED_AAUDIO=pass"
        extra = "ARMR_OPENSL_CALLBACK_DESTROY=pass" if wave else "ARMR_LINKED_AAUDIO_CALLBACK=pass"
        if run.returncode or tag not in run.stdout or extra not in run.stdout or (loop and "ARMR_OPENSL_FD_LOOP=pass" not in run.stdout):
            raise RuntimeError(run.stdout)
        if positions and "ARMR_OPENSL_WAVE_POSITIONS=pass marker=1" not in run.stdout:
            raise RuntimeError(run.stdout)
        if ogg and "ARMR_OPENSL_OGG=pass" not in run.stdout:
            raise RuntimeError(run.stdout)
        if mp3 and "ARMR_OPENSL_MP3=pass" not in run.stdout:
            raise RuntimeError(run.stdout)
        if pan and "ARMR_OPENSL_WAVE_PAN=pass" not in run.stdout:
            raise RuntimeError(run.stdout)
        if events and f"ARMR_OPENSL_WAVE_EVENTS=pass head_at_end={6 if ogg or mp3 else 5 if positions else 4 if loop else 3}" not in run.stdout:
            raise RuntimeError(run.stdout)
        if uri and "ARMR_OPENSL_URI_WAVE=pass" not in run.stdout:
            raise RuntimeError(run.stdout)
        if len(result)!=1 or result[0][:3] != (len(expected), 0, 0):
            raise RuntimeError(f"wrong marker count/unexpected frames/trailing bytes: {result}")
        print(f"PASS: all {len(expected) + result[0][3]} owned stereo PCM markers reached virtual ALSA in order")

if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("smoke", "plugin"):
        p.add_argument(name, type=Path)
    p.add_argument("fixture", nargs="?", type=Path)
    p.add_argument("--wave", action="store_true", help="use the embedded OpenSL FD WAV acceptance check")
    p.add_argument("--loop", action="store_true", help="exercise and inspect actual repeated OpenSL FD playback")
    p.add_argument("--uri", action="store_true", help="exercise mounted WAV file URI playback and rejection of remote URI/path escapes")
    p.add_argument("--events", action="store_true", help="verify HEADATEND for drained WAVs, not for looping/aborted playback")
    p.add_argument("--pan", action="store_true", help="check actual stereo balance, mono panning, and disabling stereo placement")
    p.add_argument("--ogg", action="store_true", help="generate an owned nonmusical Vorbis signal with FFmpeg and compare real decoded seek/replay output")
    p.add_argument("--mp3", action="store_true", help="generate owned stereo MP3 PCM markers and verify actual gapless seek/replay")
    p.add_argument("--positions", action="store_true", help="verify markers and periodic callbacks over consumed PCM and a seek past the marker")
    check(**vars(p.parse_args()))
