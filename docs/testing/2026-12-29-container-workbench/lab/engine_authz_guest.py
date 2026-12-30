"""由实验启动器通过私有 Lima 的标准输入在来宾内执行。"""

import base64
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import time

ROOT = Path("/run/operlith-engine-authz")
UNIT = Path("/run/systemd/system/operlith-engine-authz.service")
SPEC = Path("/etc/docker/plugins/operlith-engine-authz.spec")
CONFIG = Path("/etc/docker/daemon.json")
SERVICE = "operlith-engine-authz.service"


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def systemctl(*args):
    result = subprocess.run(["systemctl", *args], capture_output=True, text=True, timeout=120)
    require(result.returncode == 0, "来宾服务操作失败")
    return result.stdout.strip()


def owned():
    require(ROOT.is_dir() and not ROOT.is_symlink() and (ROOT / "owner").read_text() == token,
            "实验目录归属不符")


def restore():
    owned()
    original = json.loads((ROOT / "original.json").read_text())
    if original["exists"]:
        CONFIG.write_bytes(base64.b64decode(original["data"]))
        CONFIG.chmod(original["mode"])
    else:
        CONFIG.unlink(missing_ok=True)
    # 先恢复 Docker 配置，再停止插件，避免 daemon 继续依赖已停止的服务。
    systemctl("restart", "docker.service")
    active = subprocess.run(["systemctl", "is-active", "--quiet", SERVICE]).returncode == 0
    if active:
        systemctl("stop", SERVICE)
    UNIT.unlink(missing_ok=True)
    SPEC.unlink(missing_ok=True)
    systemctl("daemon-reload")
    shutil.rmtree(ROOT)


def install():
    require(not any(path.exists() for path in (ROOT, UNIT, SPEC)), "实验路径已存在")
    original = CONFIG.read_bytes() if CONFIG.exists() else b"{}"
    config = json.loads(original)
    require(isinstance(config, dict) and not config.get("authorization-plugins"),
            "来宾已有授权插件配置")
    mode = stat.S_IMODE(CONFIG.stat().st_mode) if CONFIG.exists() else 0o644
    saved = {"exists": CONFIG.exists(), "data": base64.b64encode(original).decode(), "mode": mode}
    ROOT.mkdir(mode=0o700)
    (ROOT / "owner").write_text(token)
    (ROOT / "original.json").write_text(json.dumps(saved))
    try:
        (ROOT / "plugin.py").write_text(plugin_source)
        helper = ROOT / "set-detail-policy"
        helper.write_text(plugin_source)
        helper.chmod(0o700)
        (ROOT / "counts.json").write_text('{"allowed": 0, "denied": 0}\n')
        UNIT.parent.mkdir(parents=True, exist_ok=True)
        UNIT.write_text("[Unit]\nDescription=Operlith isolated test authorization plugin\n"
                        "[Service]\nExecStart=/usr/bin/python3 /run/operlith-engine-authz/plugin.py\n"
                        "Restart=on-failure\n")
        SPEC.parent.mkdir(parents=True, exist_ok=True)
        SPEC.write_text("unix:///run/operlith-engine-authz/plugin.sock\n")
        systemctl("daemon-reload")
        systemctl("start", SERVICE)
        deadline = time.monotonic() + 10
        while not (ROOT / "plugin.sock").is_socket() and time.monotonic() < deadline:
            time.sleep(0.1)
        require((ROOT / "plugin.sock").is_socket(), "授权插件未启动")
        config["authorization-plugins"] = ["operlith-engine-authz"]
        CONFIG.parent.mkdir(parents=True, exist_ok=True)
        CONFIG.write_text(json.dumps(config))
        systemctl("restart", "docker.service")
    except Exception:
        restore()
        raise


def main():
    if operation == "install":
        install()
    elif operation == "state":
        if not ROOT.exists():
            print(json.dumps({"installed": False, "bound": False}))
            return
        owned()
        print(json.dumps({"installed": True, "bound": (ROOT / "container-id").exists()}))
    elif operation == "restore":
        restore()
    elif operation == "bind":
        owned()
        require(re.fullmatch(r"[a-f0-9]{64}", container_id) and not (ROOT / "container-id").exists(),
                "绑定目标无效")
        (ROOT / "container-id").write_text(container_id + "\n")
    elif operation == "counts":
        owned()
        print((ROOT / "counts.json").read_text())
    else:
        raise ValueError("未知操作")


if __name__ == "__main__":
    main()
