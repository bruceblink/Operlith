"""仅重放专属 C0 容器经核对的暂停与恢复事件。"""

from functools import partial
import json
import os
import stat
import threading
import time

import endpoint_hold
import endpoint_proxy
import event_proxy

FRAMES = 20_000
MAX_BATCH_BYTES = 256 * 1024


def trigger(directory):
    fd = os.open(directory / "replay", os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    try:
        info = os.fstat(fd)
        if (not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid()
                or stat.S_IMODE(info.st_mode) != 0o600 or info.st_size > 32):
            raise ValueError("重放控制文件无效")
        value = os.read(fd, 33).decode("ascii").strip()
        if value not in ("idle", "run"):
            raise ValueError("重放控制值无效")
        return value
    finally:
        os.close(fd)


class ReplayState(endpoint_proxy.HoldingState):
    def __init__(self, directory):
        self.local = threading.local()
        super().__init__(directory)
        self.frames = []
        with self.lock:
            self.values.update(replayed=0, replay_done=0, replay_failed=0, replay_captured=0,
                               replay_started=0, captured_unpause=0)
            self.save()

    def increment(self, **changes):
        if changes.get("forwarded") and getattr(self.local, "withheld", False):
            self.local.withheld = False
            changes.pop("forwarded")
        if changes:
            super().increment(**changes)

    def action(self, line, identifier):
        try:
            event = json.loads(line)
        except (ValueError, TypeError):
            return None
        if not event_proxy.matching_event(event, identifier) or len(line) > event_proxy.MAX_EVENT:
            return None
        return event.get("Action") or event.get("status")

    def withhold(self, line, identifier):
        if self.action(line, identifier) != "unpause":
            return False
        with self.lock:
            if self.refresh()[0] == "hold" and len(self.frames) == 1:
                self.frames.append(bytes(line))
                self.increment(replay_captured=1, captured_unpause=1)
                self.local.withheld = True
                return True
        return False

    def capture_pause(self, line, identifier):
        if self.action(line, identifier) != "pause":
            return
        with self.lock:
            if self.refresh()[0] == "hold" and not self.frames:
                self.frames.append(bytes(line))
                self.increment(replay_captured=1)

    def batch_frames(self, pause, unpause, pairs):
        return (unpause + pause) * pairs, {"replayed": pairs * 2}

    def claim(self):
        with self.lock:
            if (self.refresh()[0] != "hold" or self.values["held"] != 1
                    or len(self.frames) != 2 or self.values["replay_started"]
                    or self.values["replay_failed"]):
                return None
            self.increment(replay_started=1)
            return tuple(self.frames)


class EventWriter:
    def __init__(self, writer, state, identifier):
        self.writer = writer
        self.state = state
        self.identifier = identifier
        self.lock = threading.Lock()

    def __getattr__(self, name):
        return getattr(self.writer, name)

    def write(self, data):
        with self.lock:
            if data.startswith(b"{") and self.state.withhold(data, self.identifier):
                # 基类在本次写入后计数，线程标记使暂存帧不计为真实转发。
                return len(data)
            result = self._write_complete(data)
            if data.startswith(b"{"):
                self.state.capture_pause(data, self.identifier)
            return result

    def _write_complete(self, data):
        # 短写可能已发出半帧，不能整批重发、留作重放或计为成功。
        if self.writer.write(data) != len(data):
            raise OSError("事件数据未完整写入")
        return len(data)

    def batch(self, data):
        with self.lock:
            self._write_complete(data)
            self.writer.flush()


def replay(writer, state, stopped, connection):
    """只重放已核对的两条真实事件，分批写出并记录实际完成数。"""
    try:
        while not stopped.wait(0.02):
            if trigger(state.directory) == "run":
                break
        else:
            return
        frames = state.claim()
        if not frames:
            raise ValueError("缺少已核对的暂停与恢复事件")
        pause, unpause = frames
        # 溢出模式可能只送出两条较长的暂停帧。
        batch_pairs = min(256, MAX_BATCH_BYTES // (2 * max(len(pause), len(unpause))))
        if batch_pairs < 1:
            raise ValueError("事件超过批次上限")
        deadline = time.monotonic() + 18
        remaining = FRAMES
        while remaining:
            if (stopped.is_set() or state.stop.is_set() or time.monotonic() >= deadline
                    or state.refresh()[0] != "hold" or event_proxy.downstream_closed(connection)):
                raise OSError("重放已停止")
            pairs = min(batch_pairs, remaining // 2)
            batch, counts = state.batch_frames(pause, unpause, pairs)
            writer.batch(batch)
            state.increment(**counts)
            remaining -= pairs * 2
        state.increment(replay_done=1)
    except (OSError, ValueError, UnicodeError):
        state.increment(replay_failed=1)


class ReplayHandler(endpoint_proxy.HoldingHandler):
    def events(self, epoch):
        original = self.wfile
        writer = EventWriter(original, self.server.state, self.server.container_id)
        stopped = threading.Event()
        worker = threading.Thread(target=replay, args=(writer, self.server.state, stopped, self.connection),
                                  daemon=True)
        self.wfile = writer
        worker.start()
        try:
            return super().events(epoch)
        finally:
            stopped.set()
            worker.join(timeout=3)
            self.wfile = original


def main(state_class=ReplayState):
    event_proxy.MODES.add("hold")
    # 仅重放入口延长列表等待，旧代理仍使用原来的 12 秒。
    endpoint_proxy.wait_for_release = partial(endpoint_hold.wait_for_release, timeout=20)
    event_proxy.State = state_class
    event_proxy.Handler = ReplayHandler
    event_proxy.main()


if __name__ == "__main__":
    main()
