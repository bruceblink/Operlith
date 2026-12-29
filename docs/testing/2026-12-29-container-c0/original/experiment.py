"""Independent mechanism model, not Operlith executable code. Python 3.12, no network."""
import asyncio, random, unittest
from collections import deque

CAP, LINES, BYTES = 128, 5000, 2*1024*1024

class Window:
    def __init__(self): self.q=deque(); self.n=0; self.evicted=0
    def append(self,b):
        if len(b)>BYTES: self.evicted+=1; return
        while self.q and (len(self.q)>=LINES or self.n+len(b)>BYTES):
            self.n-=len(self.q.popleft()); self.evicted+=1
        self.q.append(b); self.n+=len(b)

class Epoch:
    def __init__(self): self.epoch=0; self.state=None
    def switch(self): self.epoch+=1; self.state=None; return self.epoch
    def apply(self,e,value):
        if e!=self.epoch: return False
        self.state=value; return True

class ModelTests(unittest.IsolatedAsyncioTestCase):
    async def test_queue_backpressure_order(self):
        q=asyncio.Queue(CAP); received=[]; peak=0
        async def produce():
            nonlocal peak
            for i in range(20000):
                await q.put(i); peak=max(peak,q.qsize())
            await q.put(None)
        async def consume():
            while (x:=await q.get()) is not None:
                received.append(x)
                if x%17==0: await asyncio.sleep(0)
        await asyncio.gather(produce(),consume())
        self.assertEqual(received,list(range(20000))); self.assertEqual(peak,CAP)
        print(f"queue: delivered={len(received)} peak={peak}")
    async def test_cancel_blocked_producer(self):
        q=asyncio.Queue(1); await q.put(1)
        task=asyncio.create_task(q.put(2)); await asyncio.sleep(0)
        self.assertFalse(task.done()); task.cancel()
        with self.assertRaises(asyncio.CancelledError): await task
        self.assertEqual(q.get_nowait(),1); self.assertTrue(task.done())
    async def test_window_limits(self):
        w=Window(); rng=random.Random(42)
        for _ in range(40000):
            w.append(b'x'*rng.randint(1,2048))
            self.assertLessEqual(w.n,BYTES); self.assertLessEqual(len(w.q),LINES)
        self.assertEqual(w.n,sum(map(len,w.q))); self.assertEqual(len(w.q)+w.evicted,40000)
        print(f"window: bytes={w.n} lines={len(w.q)} evicted={w.evicted}")
    async def test_epoch_drops_old_results(self):
        v=Epoch(); old=v.switch(); new=v.switch()
        self.assertTrue(v.apply(new,"new")); self.assertFalse(v.apply(old,"old")); self.assertEqual(v.state,"new")
    async def test_event_reconcile(self):
        # Events are invalidations, NOT a reliable ordered change log.
        # Reinspect the object from the authority; ordering and duplicates are harmless.
        rng=random.Random(42)
        for _ in range(600):
            authority={str(i):rng.choice(("running","exited")) for i in range(30)}
            cache={k:"old" for k in authority}
            events=list(authority)*2; rng.shuffle(events)
            for id in events: cache[id]=authority[id]
            self.assertEqual(cache,authority)
            # disconnect or overflow => authoritative snapshot replaces cache
            del authority["0"]; cache=dict(authority)
            self.assertEqual(cache,authority)
    async def test_utf8_frame_boundary_model(self):
        b="中文".encode()
        naive=b[:2].decode(errors="replace")+b[2:].decode(errors="replace")
        self.assertNotEqual(naive,"中文")
        import codecs
        d=codecs.getincrementaldecoder("utf-8")()
        self.assertEqual(d.decode(b[:2])+d.decode(b[2:],final=True),"中文")
    async def test_compose_origin_policy(self):
        def actions(config_known, writable, endpoint_match):
            return writable and config_known and endpoint_match
        self.assertFalse(actions(False,True,True))
        self.assertFalse(actions(True,False,True))
        self.assertFalse(actions(True,True,False))
        self.assertTrue(actions(True,True,True))
    async def test_unknown_operation_outcome(self):
        authority={"state":"running"} # request acknowledged by engine, reply was lost
        client_outcome="unknown"
        self.assertEqual(client_outcome,"unknown")
        self.assertEqual(authority["state"],"running") # readback; do not retry blindly

if __name__=="__main__": unittest.main(verbosity=2)
