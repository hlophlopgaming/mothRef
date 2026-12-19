# SPDX-License-Identifier: GPL-3.0-or-later
"""Launch the extracted Windows build, then reuse the interrupted session."""
import os
from pathlib import Path
import subprocess
import tempfile
import time

root = Path(tempfile.mkdtemp())
env = dict(os.environ, LOCALAPPDATA=str(root), WGPU_BACKEND="vulkan",
           RUST_LOG="mothref=info,moth_render=info")
exe = Path("mothref.exe").resolve()


def check(log, software):
    print(log[-3000:], flush=True)
    for marker in ["Windows UHD test 2", "window created", "initial adapter", f"software={str(software).lower()}",
                   "creating window surface", "creating graphics device", "backend: Dx12",
                   "device ready", "configuring surface", "creating render pipelines",
                   "acquiring first frame", "submitting first frame", "first frame presented"]:
        assert marker in log, marker
    assert log.count("first frame presented") == 1
    if software:
        assert "device_type: Cpu" in log and "backends=Backends(DX12)" in log
    else:
        assert "VULKAN" in log


for software in (False, True):
    with open(root / "startup.log", "wb") as stream:
        process = subprocess.Popen([exe] + (["--software"] if software else []),
                                   env=env, stderr=stream)
        try:
            time.sleep(8)
            log = (root / "startup.log").read_text(errors="replace")
            assert process.poll() is None, (process.returncode, log[-3000:])
            check(log, software)
            assert ("previous run did not close normally" in log) == software
        finally:
            process.kill()
            process.wait()

# Run the same double-click helper a tester will use, including a clean window close.
with subprocess.Popen(["cmd.exe", "/d", "/c", "Diagnose.cmd"], env=env) as helper:
    time.sleep(8)
    subprocess.run(["powershell.exe", "-NoProfile", "-Command",
                    "if (-not (Get-Process mothref -ErrorAction Stop).CloseMainWindow()) { exit 1 }"],
                   check=True)
    assert helper.wait(timeout=45) == 0
report, = Path.cwd().glob("MothRef-UHD-*.txt")
log = report.read_text(errors="replace")
check(log, False)
assert "MothRef exit code: 0" in log and "Recent Windows Application Error" in log
