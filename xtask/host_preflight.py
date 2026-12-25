#!/usr/bin/env python3
"""Read-only host prerequisite inventory (presence, not a runtime or sandbox test)."""
import ctypes.util
import json
import os
import platform
import shutil

def has(name):
    return shutil.which(name) is not None

def main():
    system=platform.system()
    tools={name:has(name) for name in ("git","cargo","rustc","cmake","ninja","clang","python3")}
    result={
        "scope":"host prerequisites only; no dependency installation, arbitrary package, desktop session, or security test",
        "system":system,
        "arch":platform.machine(),
        "tools_on_path":tools,
        "cpu_count":os.cpu_count(),
        "actual_native_runtime":"unverified",
        "arbitrary_apk_admission":"disabled",
        "hardware_render_input_audio":"unverified",
        "google_services":"unsupported",
    }
    if system == "Linux":
        result["linux_observations"]={
            "supported_sandbox_tool_on_path":has("bwrap"),
            "x11_display_variable_present":bool(os.environ.get("DISPLAY")),
            "wayland_display_variable_present":bool(os.environ.get("WAYLAND_DISPLAY")),
            "egl_loader_discoverable":bool(ctypes.util.find_library("EGL")),
            "gles_loader_discoverable":bool(ctypes.util.find_library("GLESv2")),
            "dri_directory_present":os.path.isdir("/dev/dri"),
            "snd_directory_present":os.path.isdir("/dev/snd"),
            "sandbox_enforcement":"unverified",
        }
    elif system == "Windows":
        result["windows_observations"]={
            "powershell_on_path":has("powershell") or has("pwsh"),
            "msvc_cl_on_path":has("cl"),
            "native_build_may_require_developer_prompt":True,
            "job_appcontainer_enforcement":"unverified",
        }
    else:
        result["target_support"]="unverified_non_target_os"
    print(json.dumps(result,indent=2))

if __name__=="__main__":
    main()
