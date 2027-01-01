#!/usr/bin/env python3
"""Functional gates for automatic mixed-library selection in owned_mixed_run.

Usage: python3 tests/migration/auto_mixed_library.py PATH/TO/owned_mixed_run

The runner must accept `--trusted-owned-apk APK` without a logical library
argument. No binary fixtures are committed; all APKs are derived in a temporary
directory from the existing source fixture builder.
"""
import hashlib
import os
import re
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BUILDER = ROOT / "fixtures/migration/dex-activity/build_fixture.py"
ANSI = re.compile(r"\x1b\[[0-?]*[ -/]*[@-~]")
TIMEOUT = 120
SUMMARY = "ARMR_OWNED_MIXED_RUN "
ARM64_MEMBER = "lib/arm64-v8a/libarmr_arithmetic.so"
ADDED_MEMBER = "lib/arm64-v8a/libadded_aux.so"

IDENTITIES = {
    "original": {
        "package": "dev.armr.dexfixture",
        "tag": "ARMR_DEX_OWNED",
        "logical": "armr_arithmetic",
    },
    "alternate": {
        "package": "org.armr.calcprobe",
        "tag": "ARMR_ALT_ARITH_OK",
        "logical": "armr_calcprobe",
    },
}


def invoke(argv, env=None):
    try:
        return subprocess.run(
            argv,
            text=True,
            encoding="utf-8",
            errors="replace",
            capture_output=True,
            timeout=TIMEOUT,
            env=env,
        )
    except (OSError, subprocess.TimeoutExpired) as exc:
        raise SystemExit(f"could not complete {argv!r}: {exc}")


def combined(result):
    return result.stdout + "\n" + result.stderr


def clean_lines(text):
    return ANSI.sub("", text).splitlines()


def checked(stage, result):
    if result.returncode != 0:
        raise SystemExit(
            f"{stage} failed ({result.returncode})\n{combined(result)}"
        )
    return result


def summary_fields(text):
    lines = [line for line in clean_lines(text) if line.startswith(SUMMARY)]
    if len(lines) != 1:
        raise SystemExit(
            f"expected exactly one {SUMMARY.strip()} summary, got {len(lines)}\n"
            + text
        )
    fields = {}
    for match in re.finditer(r'(\w+)=("(?:[^"\\]|\\.)*"|\S+)', lines[0]):
        key, value = match.groups()
        if value.startswith('"') and value.endswith('"'):
            value = value[1:-1]
        fields[key] = value
    return fields, lines[0]


def guest_log_lines(text):
    return [line for line in clean_lines(text) if line.startswith("guest_log ")]


def success_marker(tag):
    return f'guest_log tag="{tag}" message="onCreate executed"'


def write_apk(path, members):
    with zipfile.ZipFile(path, "x", allowZip64=False) as archive:
        for name, data in members:
            info = zipfile.ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_STORED
            info.external_attr = 0o100644 << 16
            archive.writestr(info, data)


def build_fixture(tmp, name, flags):
    directory = tmp / name
    checked(
        f"{name} fixture build",
        invoke([sys.executable, str(BUILDER), "--out", str(directory), *flags]),
    )
    apk = directory / "owned-dex.apk"
    if not apk.is_file():
        raise SystemExit(f"{name} fixture build produced no APK")
    return apk


def run_auto(runner, apk):
    result = invoke([str(runner), "--trusted-owned-apk", str(apk)])
    return result, combined(result)


def assert_markers_absent(text, label):
    logs = guest_log_lines(text)
    if logs:
        raise SystemExit(f"{label} produced guest logs: {logs}\n{text}")
    for identity in IDENTITIES.values():
        if success_marker(identity["tag"]) in text:
            raise SystemExit(f"{label} produced a success marker\n{text}")


def assert_auto_success(runner, apk, identity, label):
    result, text = run_auto(runner, apk)
    if result.returncode != 0:
        raise SystemExit(
            f"{label} auto run failed ({result.returncode})\n{text}"
        )
    fields, line = summary_fields(text)
    expected = {
        "package": identity["package"],
        "logical": identity["logical"],
        "native_calls": "2",
        "finished": "true",
        "sessions_opened": "1",
        "load_requests_ok": "1",
        "guest_logs": "1",
    }
    for key, want in expected.items():
        if fields.get(key) != want:
            raise SystemExit(
                f"{label} summary field {key} expected {want!r}, "
                f"got {fields.get(key)!r}\n{text}"
            )
    logs = guest_log_lines(text)
    want_log = success_marker(identity["tag"])
    if logs != [want_log]:
        raise SystemExit(
            f"{label} guest markers expected [{want_log!r}], got {logs!r}\n{text}"
        )
    for other in IDENTITIES.values():
        if other["tag"] != identity["tag"] and success_marker(other["tag"]) in text:
            raise SystemExit(
                f"{label} emitted the wrong identity marker {other['tag']!r}\n{text}"
            )
    print(f"{label}: {line}")


def library_env(library):
    env = dict(os.environ)
    env['ARMR_HOME'] = str(library)
    return env


def installed_paths(text, library):
    clean = ANSI.sub('', text)
    patterns = {
        'payload': r'^\s*game files:\s*(.+?)\s*$',
        'save': r'^\s*save data\s*:\s*(.+?)\s*$',
    }
    paths = {}
    for key, pattern in patterns.items():
        matches = re.findall(pattern, clean, flags=re.MULTILINE)
        if len(matches) != 1:
            raise SystemExit(
                f'expected one installed {key} path, got {matches!r}\n{text}'
            )
        path = Path(matches[0])
        if not path.is_absolute():
            path = library / path
        paths[key] = path.resolve()
    payload = paths['payload']
    save = paths['save']
    if payload != (library / 'payload').resolve() or save != (library / 'saves').resolve():
        raise SystemExit('installed paths do not match the disposable library schema')
    if not payload.is_dir():
        raise SystemExit(f'installed payload is not a directory: {payload}')
    if not save.is_dir():
        raise SystemExit(f'installed save data is not a directory: {save}')
    return paths


def tree_digest(directory):
    digest = hashlib.sha256()
    entries = sorted(
        (path.relative_to(directory).as_posix(), path)
        for path in directory.rglob('*')
        if path.is_file()
    )
    for relative, path in entries:
        name = relative.encode('utf-8')
        data = path.read_bytes()
        digest.update(len(name).to_bytes(8, 'big'))
        digest.update(name)
        digest.update(len(data).to_bytes(8, 'big'))
        digest.update(data)
    return digest.hexdigest()


def prepare_mixed(runner, apk, library):
    return invoke(
        [
            str(runner),
            'prepare-managed',
            '--trusted-owned-mixed-apk',
            str(apk),
            str(library),
        ]
    )


def import_installed(runner, apk, library, force):
    argv = [str(runner), 'import', 'app', str(apk)]
    if force:
        argv.append('--force')
    return invoke(argv, env=library_env(library))


def run_installed(runner, library, *options):
    result = invoke(
        [str(runner), 'run', 'app', *options],
        env=library_env(library),
    )
    return result, combined(result)


def assert_installed_mixed(
    runner, library, identity, label, native_calls, guest_logs
):
    result, text = run_installed(
        runner, library, '--trusted-owned-mixed-apk'
    )
    if result.returncode != 0:
        raise SystemExit(
            f'{label} installed run failed ({result.returncode})\n{text}'
        )
    fields, line = summary_fields(text)
    expected = {
        'package': identity['package'],
        'logical': identity['logical'],
        'native_calls': native_calls,
        'finished': 'true',
        'sessions_opened': '1',
        'load_requests_ok': '1',
        'guest_logs': guest_logs,
    }
    for key, want in expected.items():
        if fields.get(key) != want:
            raise SystemExit(
                f'{label} installed summary field {key} expected {want!r}, '
                f'got {fields.get(key)!r}\n{text}'
            )
    if guest_logs == '1':
        logs = guest_log_lines(text)
        want_log = success_marker(identity['tag'])
        if logs != [want_log]:
            raise SystemExit(
                f'{label} installed guest markers expected [{want_log!r}], '
                f'got {logs!r}\n{text}'
            )
        for other in IDENTITIES.values():
            other_tag = other['tag']
            if other_tag != identity['tag'] and success_marker(other_tag) in text:
                raise SystemExit(
                    f'{label} installed emitted wrong identity marker '
                    f'{other_tag!r}\n{text}'
                )
    else:
        assert_markers_absent(text, f'{label} installed')
    print(f'installed {label}: {line}')


def assert_installed_no_flag_refuses(runner, library):
    result, text = run_installed(runner, library)
    if result.returncode == 0:
        raise SystemExit(
            f'installed run without mixed trust was accepted\n{text}'
        )
    assert_markers_absent(text, 'installed run without mixed trust')
    if SUMMARY.strip() in text:
        raise SystemExit(
            f'installed run without mixed trust reported a summary\n{text}'
        )
    print('installed no-flag: refused before guest output')


def assert_legacy_flag_is_java_only(runner, library):
    result, text = run_installed(runner, library, '--trusted-owned-apk')
    if result.returncode == 0 or 'ARMR_OWNED_MIXED_RUN' in text:
        raise SystemExit(
            'old --trusted-owned-apk selected the mixed route\n' + text
        )
    assert_markers_absent(text, 'legacy Java-only flag')
    print(
        'installed legacy flag: no mixed route '
        f'(exit {result.returncode})'
    )


def assert_installed_rejected(runner, apk, library, label, pattern):
    prepared = prepare_mixed(runner, apk, library)
    text = combined(prepared)
    if prepared.returncode == 0 or library.exists():
        raise SystemExit(f'installed {label} was not refused before staging\n{text}')
    assert_markers_absent(text, f'installed {label}')
    if SUMMARY.strip() in text:
        raise SystemExit(f'installed {label} reported a run summary\n{text}')
    if not re.search(pattern, text, flags=re.IGNORECASE):
        raise SystemExit(
            f'installed {label} failed without a relevant refusal\n{text}'
        )
    print(f'installed {label}: refused')


def installed_checks(runner, tmp):
    normal_apk = build_fixture(
        tmp, 'installed-normal-apk', ['--mixed-call']
    )
    alternate_apk = build_fixture(
        tmp,
        'installed-alternate-apk',
        ['--mixed-call', '--mixed-identity', 'alternate'],
    )
    altered_apk = build_fixture(
        tmp,
        'installed-altered-apk',
        ['--mixed-call', '--mixed-addend', '18'],
    )

    library = tmp / 'installed-library'
    prepared = prepare_mixed(runner, normal_apk, library)
    checked('installed normal prepare', prepared)
    paths = installed_paths(combined(prepared), library)
    if (paths['payload'] / 'base.apk').read_bytes() != normal_apk.read_bytes():
        raise SystemExit('installed base.apk differs from original')
    assert_installed_mixed(
        runner, library, IDENTITIES['original'], 'normal', '2', '1'
    )
    assert_installed_no_flag_refuses(runner, library)
    assert_legacy_flag_is_java_only(runner, library)

    alternate_library = tmp / 'installed-alternate-library'
    alternate_prepared = prepare_mixed(
        runner, alternate_apk, alternate_library
    )
    checked('installed alternate prepare', alternate_prepared)
    assert_installed_mixed(
        runner,
        alternate_library,
        IDENTITIES['alternate'],
        'alternate',
        '2',
        '1',
    )

    # This sentinel is written by the harness, not by the guest.
    sentinel_data = b'harness-owned installed mixed save sentinel\n'
    sentinel = paths['save'] / 'auto-mixed-save-sentinel.txt'
    sentinel.write_bytes(sentinel_data)

    updated = import_installed(runner, altered_apk, library, True)
    checked('installed force update', updated)
    updated_paths = installed_paths(combined(updated), library)
    if updated_paths != paths:
        raise SystemExit(
            'installed force update changed payload or save paths: '
            f'{paths!r} -> {updated_paths!r}\n{combined(updated)}'
        )
    if sentinel.read_bytes() != sentinel_data:
        raise SystemExit(
            'installed force update changed or removed the save sentinel\n'
            + combined(updated)
        )
    if (paths['payload'] / 'base.apk').read_bytes() != altered_apk.read_bytes():
        raise SystemExit('installed updated base.apk differs from replacement')
    print('installed force update: save sentinel preserved')
    assert_installed_mixed(
        runner,
        library,
        IDENTITIES['original'],
        'altered after update',
        '1',
        '0',
    )

    with zipfile.ZipFile(normal_apk) as source:
        members = [
            (info.filename, source.read(info.filename))
            for info in source.infolist()
        ]
        source_elf = source.read(ARM64_MEMBER)
    ambiguous_apk = tmp / 'installed-ambiguous.apk'
    write_apk(ambiguous_apk, members + [(ADDED_MEMBER, source_elf)])
    assert_installed_rejected(
        runner,
        ambiguous_apk,
        tmp / 'installed-ambiguous-library',
        'ambiguous archive',
        r'ambig|multiple|more than one|more than 1|found (?:2|two)|'
        r'exactly one.*librar|two .*librar|conflict',
    )
    no_elf_apk = tmp / 'installed-no-elf.apk'
    write_apk(
        no_elf_apk,
        [
            (name, data)
            for name, data in members
            if not name.startswith('lib/arm64-v8a/')
        ],
    )
    assert_installed_rejected(
        runner,
        no_elf_apk,
        tmp / 'installed-no-elf-library',
        'no-ELF archive',
        r'elf|arm64|native|librar',
    )

    broken_elf_apk = tmp / 'installed-broken-elf.apk'
    write_apk(
        broken_elf_apk,
        [(name, b'not ELF' if name == ARM64_MEMBER else data) for name, data in members],
    )
    assert_installed_rejected(
        runner, broken_elf_apk, tmp / 'installed-broken-elf-library',
        'bad ELF header', r'ELF.*(load plan|header)',
    )
    # Rename only the authored SysV-hashed export, preserving the ELF string
    # length, layout, SONAME, code and ZIP entry. The original DEX is unchanged.
    previous_symbol = b'Java_dev_armr_dexfixture_OwnedActivity_transform\x00'
    other_symbol = b'Java_dev_armr_dexfixture_OwnedActivity_alterFunc\x00'
    if len(previous_symbol) != len(other_symbol) or source_elf.count(previous_symbol) != 1:
        raise SystemExit('owned fixture no longer has the expected single JNI symbol')
    wrong_export = source_elf.replace(previous_symbol, other_symbol)
    wrong_export_apk = tmp / 'installed-wrong-export.apk'
    write_apk(
        wrong_export_apk,
        [(name, wrong_export if name == ARM64_MEMBER else data) for name, data in members],
    )
    assert_installed_rejected(
        runner, wrong_export_apk, tmp / 'installed-wrong-export-library',
        'wrong native export', r'no exact static JNI export',
    )
    payload_before = tree_digest(paths['payload'])
    save_before = tree_digest(paths['save'])
    corrupted_apk = tmp / 'installed-corrupted.apk'
    corrupted_apk.write_bytes(altered_apk.read_bytes()[:64])
    for label, candidate in (
        ('corrupted', corrupted_apk),
        ('wrong-package', alternate_apk),
        ('bad-elf', broken_elf_apk),
        ('wrong-export', wrong_export_apk),
    ):
        result = import_installed(runner, candidate, library, True)
        text = combined(result)
        if result.returncode == 0:
            raise SystemExit(
                f'installed {label} reimport was accepted\n{text}'
            )
        if tree_digest(paths['payload']) != payload_before:
            raise SystemExit(
                f'installed {label} reimport changed the payload\n{text}'
            )
        if tree_digest(paths['save']) != save_before:
            raise SystemExit(
                f'installed {label} reimport changed the save data\n{text}'
            )
        if sentinel.read_bytes() != sentinel_data:
            raise SystemExit(
                f'installed {label} reimport changed the save sentinel\n{text}'
            )
        print(
            f'installed {label} reimport: refused, payload and save preserved'
        )


def main():
    args = sys.argv[1:]
    installed = False
    if '--installed' in args:
        installed = True
        args = [arg for arg in args if arg != '--installed']
    if len(args) != 1:
        raise SystemExit(
            f'usage: {Path(sys.argv[0]).name} [--installed] '
            'PATH/TO/owned_mixed_run_or_armr'
        )
    runner = Path(args[0]).resolve()
    if not runner.is_file() or not BUILDER.is_file():
        raise SystemExit(f'need built owned_mixed_run or armr and {BUILDER}')

    with tempfile.TemporaryDirectory(prefix='armr-auto-mixed-') as raw:
        tmp = Path(raw)
        if installed:
            installed_checks(runner, tmp)
            return
        normal_apk = build_fixture(
            tmp, "normal-apk", ["--mixed-call"]
        )
        alternate_apk = build_fixture(
            tmp,
            "alternate-apk",
            ["--mixed-call", "--mixed-identity", "alternate"],
        )
        altered_apk = build_fixture(
            tmp,
            "altered-apk",
            ["--mixed-call", "--mixed-addend", "18"],
        )

        with zipfile.ZipFile(normal_apk) as normal_zip, \
             zipfile.ZipFile(altered_apk) as altered_zip:
            if normal_zip.read("classes.dex") != altered_zip.read("classes.dex"):
                raise SystemExit(
                    "altered immediate control changed DEX bytes unexpectedly"
                )
            normal_elf = normal_zip.read(ARM64_MEMBER)
            altered_elf = altered_zip.read(ARM64_MEMBER)
            if normal_elf == altered_elf:
                raise SystemExit(
                    "altered immediate control did not change the native ELF instruction"
                )

        assert_auto_success(runner, normal_apk, IDENTITIES["original"], "normal")
        assert_auto_success(
            runner, alternate_apk, IDENTITIES["alternate"], "alternate"
        )

        result, text = run_auto(runner, altered_apk)
        if result.returncode != 0:
            raise SystemExit(
                f"altered immediate control failed ({result.returncode})\n{text}"
            )
        fields, line = summary_fields(text)
        for key, want in {
            "package": IDENTITIES["original"]["package"],
            "logical": IDENTITIES["original"]["logical"],
            "native_calls": "1",
            "finished": "true",
            "sessions_opened": "1",
            "load_requests_ok": "1",
            "guest_logs": "0",
        }.items():
            if fields.get(key) != want:
                raise SystemExit(
                    f"altered control summary field {key} expected {want!r}, "
                    f"got {fields.get(key)!r}\n{text}"
                )
        assert_markers_absent(text, "altered control")
        print(f"altered-control: {line}")

        with zipfile.ZipFile(normal_apk) as source:
            members = [
                (info.filename, source.read(info.filename))
                for info in source.infolist()
            ]
            if not any(name == ARM64_MEMBER for name, _ in members):
                raise SystemExit("normal fixture missing its ARM64 library")
            source_elf = source.read(ARM64_MEMBER)
        ambiguous_apk = tmp / "ambiguous.apk"
        write_apk(ambiguous_apk, members + [(ADDED_MEMBER, source_elf)])
        with zipfile.ZipFile(ambiguous_apk) as archive:
            arm64_names = sorted(
                name for name in archive.namelist()
                if name.startswith("lib/arm64-v8a/")
            )
        if arm64_names != sorted([ARM64_MEMBER, ADDED_MEMBER]):
            raise SystemExit(
                f"ambiguous fixture has unexpected ARM64 members: {arm64_names}"
            )
        result, text = run_auto(runner, ambiguous_apk)
        if result.returncode == 0:
            raise SystemExit(
                f"ambiguous two-library APK was accepted\n{text}"
            )
        assert_markers_absent(text, "ambiguous archive")
        if SUMMARY.strip() in text:
            raise SystemExit(
                f"ambiguous archive reported a run summary\n{text}"
            )
        if not re.search(
            r"ambig|multiple|more than one|more than 1|found (?:2|two)|"
            r"exactly one.*librar|two .*librar|conflict",
            text,
            flags=re.IGNORECASE,
        ):
            raise SystemExit(
                "ambiguous archive did not report an explicit ambiguity refusal\n"
                + text
            )
        print("ambiguous-two-library: refused before guest output")

        no_elf_apk = tmp / "no-elf.apk"
        write_apk(
            no_elf_apk,
            [
                (name, data)
                for name, data in members
                if not name.startswith("lib/arm64-v8a/")
            ],
        )
        result, text = run_auto(runner, no_elf_apk)
        if result.returncode == 0:
            raise SystemExit(f"no-ELF APK was accepted\n{text}")
        assert_markers_absent(text, "no-ELF archive")
        if SUMMARY.strip() in text:
            raise SystemExit(f"no-ELF archive reported a run summary\n{text}")
        if not re.search(r"elf|arm64|native|librar", text, flags=re.IGNORECASE):
            raise SystemExit(
                f"no-ELF archive failed without a relevant refusal\n{text}"
            )
        print("no-elf: refused before guest output")


if __name__ == "__main__":
    main()
