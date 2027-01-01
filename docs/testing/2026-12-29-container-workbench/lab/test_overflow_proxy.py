"""验证满队列丢弃的是恢复帧，幸存帧必须完整且按序。"""

import unittest
from overflow_proxy import overflow_batch
from replay_proxy import MAX_BATCH_BYTES


class OverflowTests(unittest.TestCase):
    def test_recovery_frames_never_reach_reader(self):
        pause, resume = b'{"Action":"pause"}\n', b'{"Action":"unpause"}\n'
        for count in (1, 3, 256, 512):
            output, lost = overflow_batch(pause, resume, count)
            self.assertEqual(output, pause * count)
            self.assertEqual(lost, count)
            self.assertNotIn(resume, output)

    def test_refuses_invalid_or_oversize_batches(self):
        for count in (0, -1, 513):
            with self.assertRaises(ValueError):
                overflow_batch(b'p\n', b'u\n', count)
        with self.assertRaises(ValueError):
            overflow_batch(b'p' * (MAX_BATCH_BYTES + 1), b'u\n', 1)
