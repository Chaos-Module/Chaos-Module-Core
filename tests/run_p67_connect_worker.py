"""Exercise the opt-in ChaosConnect worker with a local, silent transport only."""
import argparse
from pathlib import Path
import struct

from unicorn.arm_const import (
    UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_SP, UC_ARM_REG_XPSR,
)
from run_p67_spp_probe import Radio, TARGET, build_probe, inputs, load_target_config
from run_p67_stock_module_checks import RETURN, SCRATCH, UC_HOOK_CODE

ENABLE, DISABLE, STATUS, PENDING = 7, 8, 9, 10
OFF, STARTING, LISTENING, CONNECTED, STOPPING, RECOVERY, AUTHORIZING = range(7)
IDLE, STREAM, RETRY = 100_000, 5_000, 500_000


class Worker(Radio):
    def __init__(self, ap):
        super().__init__(ap)
        device, profile, symbols = inputs(ap) if self.v4 else load_target_config(TARGET)
        self.entry = self.load_probe(build_probe(device, profile, symbols, None))
        self.profile = profile
        self.bindings = {s["name"]: s["address"] & ~1 for s in symbols}
        self.task = self.saved = None
        self.spawn_result = -1
        self.now_ms = 500
        self.stream = None
        self.closes = 0
        self.link_failure = False
        self.eof = False
        self.clock_failure = False
        self.spawns = 0

        def model(name, function):
            address = self.bindings[name] if isinstance(name, str) else name
            if address not in self.services:
                self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=address, end=address)
            self.services[address] = function

        if self.v4:
            # The AP initializes the seven-word attributes and sets the stack.
            model(0x0CA66ED8, lambda pid, out: self.store(out, "<I", 100))
            model(0x0CA67040, lambda: 2)
        else:
            model("nuttx_spawnattr_init", lambda out: self.store(out, "<5I", 0, 0, 0, 0, 0))
            model("nuttx_spawnattr_setstacksize", lambda out, size: self.store(out + 12, "<I", size))
        model("nuttx_task_spawn", self.spawn)
        model("nuttx_clock_gettime", self.clock)
        model("nuttx_socket", self.socket)
        model("nuttx_connect", self.connect)
        model("nuttx_read", self.receive)
        model("nuttx_close", self.close_stream)

    def store(self, address, fmt, *values):
        self.cpu.mem_write(address, struct.pack(fmt, *values))
        return 0

    def spawn(self, name, task, actions, options):
        assert self.name(name) == b"chaos.connect" and task & 1 and not actions
        assert self.cpu.mem_read(self.cpu.reg_read(UC_ARM_REG_SP), 8) == bytes(8)
        if self.v4:
            words = struct.unpack("<7I", self.cpu.mem_read(options, 28))
            # The getter writes a stack temporary, not the optional priority field.
            assert words == (0, 0, 2, 0, 0, 8192, 0), words
        else:
            assert self.cpu.mem_read(options + 12, 4) == struct.pack("<I", 8192)
        assert self.task is None
        self.spawns += 1
        if self.spawn_result > 0:
            self.task = task
        return self.spawn_result

    def clock(self, clock_id, out):
        assert clock_id == (2 if self.v4 else 1)
        seconds, fraction = divmod(self.now_ms, 1000)
        return -1 if self.clock_failure else self.store(out, "<qi", seconds, fraction * 1_000_000)

    def socket(self, family, kind, protocol):
        assert self.stream is None and (family, kind, protocol) == (1, 0x80801, 0)
        self.stream = 5
        return self.stream

    def connect(self, fd, addr, size):
        assert self.stream == fd and size == 110
        assert self.cpu.mem_read(addr, size) == b"\1\0btspp-srv-4".ljust(size, b"\0")
        return -1 if self.link_failure else 0

    def receive(self, fd, out, size):
        assert self.stream == fd and out and 0 < size <= 512
        if self.eof:
            return 0
        self.store(SCRATCH + 0x200, "<I", 11)  # EAGAIN
        return -1

    def close_stream(self, fd):
        assert self.stream == fd
        self.stream = None
        self.closes += 1
        return 0

    def ui(self, command):
        return self.call(self.entry, command)

    def step(self, status, interval):
        """Run exactly one worker turn, keeping its stack separate from UI callbacks."""
        cpu = self.cpu
        if self.saved is None:
            pc = self.task
            cpu.reg_write(UC_ARM_REG_SP, 0x201FF000)
            cpu.reg_write(UC_ARM_REG_LR, RETURN | 1)
            cpu.reg_write(UC_ARM_REG_XPSR, 0x01000000)
            cpu.reg_write(UC_ARM_REG_R0, 0)
            cpu.reg_write(UC_ARM_REG_R1, 0)
        else:
            cpu.context_restore(self.saved)
            pc = cpu.reg_read(UC_ARM_REG_LR)
            cpu.reg_write(UC_ARM_REG_R0, 0)
        end = self.bindings["nuttx_usleep"] if interval else RETURN
        cpu.emu_start(pc | 1, end, count=500_000)
        assert cpu.reg_read(UC_ARM_REG_PC) == end, hex(cpu.reg_read(UC_ARM_REG_PC))
        assert cpu.reg_read(UC_ARM_REG_R0) == interval
        assert 0x201FD000 <= cpu.reg_read(UC_ARM_REG_SP) <= 0x201FF000
        self.saved = cpu.context_save()
        assert self.ui(STATUS) == status
        assert not self.ui(PENDING)


def verify(ap):
    m = Worker(ap)
    _, unregister, listen, stop, disconnect, bonded, encrypted = m.commands
    assert m.ui(STATUS) == OFF and not m.events
    address = m.profile["boot_identity"]["build_address"]
    byte = bytes(m.cpu.mem_read(address, 1))
    m.cpu.mem_write(address, b"?")
    assert not m.ui(ENABLE) and not m.spawns
    m.cpu.mem_write(address, byte)
    assert not m.ui(ENABLE) and m.spawns == 1
    m.spawn_result = 33
    assert m.ui(ENABLE) and m.ui(ENABLE) and m.spawns == 2
    m.responses[listen] = 9
    m.step(STARTING, RETRY)
    m.responses.clear()
    m.step(LISTENING, IDLE)
    assert m.events.count("register client") == 1

    def offer():
        m.notify_proxy(0, b"btspp-srv-4")

    offer()
    m.step(LISTENING, IDLE)
    assert m.events[-2:] == [bonded, disconnect] and not m.closes
    m.link_state[bonded] = 1
    offer()
    m.step(LISTENING, IDLE)
    assert m.events[-3:] == [bonded, encrypted, disconnect] and not m.closes
    m.link_state[encrypted] = 1
    m.link_failure = True
    offer()
    m.step(LISTENING, IDLE)
    assert m.closes == 1 and m.events[-1] == disconnect
    m.link_failure = False
    offer()
    m.step(AUTHORIZING, STREAM)
    m.now_ms += 9_999
    m.step(AUTHORIZING, STREAM)
    m.now_ms += 1
    m.step(LISTENING, IDLE)
    assert m.closes == 2 and m.events[-1] == disconnect

    offer()
    m.step(AUTHORIZING, STREAM)
    m.clock_failure = True
    m.step(LISTENING, RETRY)
    assert m.closes == 3 and m.events[-1] == disconnect
    m.clock_failure = False
    offer()
    m.step(AUTHORIZING, STREAM)
    m.eof = True
    m.step(LISTENING, IDLE)
    assert m.closes == 4
    m.eof = False
    offer()
    m.step(AUTHORIZING, STREAM)
    m.notify_proxy(1)
    m.step(LISTENING, IDLE)
    assert m.closes == 5 and m.events[-1] == encrypted

    offer()
    m.step(AUTHORIZING, STREAM)
    assert m.ui(DISABLE) and m.ui(ENABLE)
    m.responses[stop] = 6
    m.step(STOPPING, RETRY)
    assert m.closes == 6 and m.events[-2:] == [disconnect, stop]
    offer()  # delayed callback from the old registration
    m.responses.clear()
    m.step(OFF, RETRY)
    assert not m.allocations and m.events.count(unregister) == 1
    m.step(LISTENING, IDLE)
    assert m.stream is None and m.spawns == 2
    m.responses[unregister] = 9
    assert m.ui(DISABLE)
    m.step(RECOVERY, 0)
    assert not m.ui(ENABLE) and m.spawns == 2
    print(f"{m.target} Connect ARM: opt-in, task retry, link checks, timeout, EOF, restart and recovery passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
