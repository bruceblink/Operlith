"""复用 C2 只读代理，仅为专属列表提供一次有界延迟。"""

import event_proxy
from endpoint_hold import claim_response, wait_for_release


class HoldingState(event_proxy.State):
    def __init__(self, directory):
        super().__init__(directory)
        with self.lock:
            self.values.update(held=0, hold_attempts=0, hold_sent=0, hold_cancelled=0, hold_expired=0)
            self.save()


class HoldingHandler(event_proxy.Handler):
    def respond(self, status, body):
        state = self.server.state
        if not claim_response(state, self.path, status, body, self.server.container_id):
            return super().respond(status, body)
        if not wait_for_release(state):
            state.increment(hold_expired=1)
            self.disconnect()
            return
        state.increment(hold_attempts=1)
        try:
            super().respond(status, body)
        except OSError:
            state.increment(hold_cancelled=1)
            raise
        else:
            state.increment(hold_sent=1)


if __name__ == "__main__":
    event_proxy.MODES.add("hold")
    event_proxy.State = HoldingState
    event_proxy.Handler = HoldingHandler
    event_proxy.main()
