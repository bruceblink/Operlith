"""在代理写入 Unix 套接字前制造可计数的丢帧，不模拟 Engine 内部溢出。"""

from queue import Full, Queue

from replay_proxy import MAX_BATCH_BYTES, ReplayState, main


def overflow_batch(pause, unpause, count):
    """每轮先填满队列，再提交恢复事件；读端只能收到旧的暂停提示。"""
    if not 1 <= count <= 512 or max(len(pause), len(unpause)) * count > MAX_BATCH_BYTES:
        raise ValueError("事件批次超限")
    pending = Queue(maxsize=1)
    output = bytearray()
    dropped = 0
    for _ in range(count):
        pending.put_nowait(pause)
        try:
            pending.put_nowait(unpause)
        except Full:
            dropped += 1
        output.extend(pending.get_nowait())
    return bytes(output), dropped


class OverflowState(ReplayState):
    def __init__(self, directory):
        super().__init__(directory)
        self.values.update(overflow_sent=0, overflow_dropped=0)
        self.save()

    def batch_frames(self, pause, unpause, pairs):
        data, lost = overflow_batch(pause, unpause, pairs * 2)
        sent = data.count(b"\n")
        return data, {"replayed": sent, "overflow_sent": sent, "overflow_dropped": lost}


if __name__ == "__main__":
    main(OverflowState)
