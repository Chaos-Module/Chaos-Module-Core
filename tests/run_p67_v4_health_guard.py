"""Verify balanced native v4 memory guards for short firmware-owned snapshots."""
import argparse
from pathlib import Path

from unicorn import UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_BASEPRI
from p67_v4_firmware import Firmware
from p67_v4_rust import load_probe


PROBE = """
#[path = "@CORE@/platform/p67_health/guard.rs"] mod guard;
#[no_mangle]
pub unsafe extern "C" fn run(out: *mut u32, status: i32) -> i32 {
    guard::critical(|| {
        let value: u32;
        core::arch::asm!("mrs {}, BASEPRI", out(reg) value, options(nostack, preserves_flags));
        out.write_volatile(value);
        if status < 0 { Err(status) } else { Ok(status) }
    }).unwrap_or_else(|e| e)
}
"""


def verify(ap):
    m = Firmware(ap)
    probe = load_probe(m, PROBE, ["run"])["run"]
    calls = []
    for name in ("fitness_guard_enter", "fitness_guard_leave"):
        addr = m.symbols[name] & ~1
        m.cpu.hook_add(UC_HOOK_CODE, lambda *_, k=name: calls.append(k), begin=addr, end=addr)
    original = 0x20008000
    for mask in (0, 32, 64, 128, 192):
        m.cpu.reg_write(UC_ARM_REG_BASEPRI, mask)
        outer = m.call("fitness_guard_enter")
        inner = m.call("fitness_guard_enter")
        assert outer == mask and inner == 128
        m.call("fitness_guard_leave", inner)
        assert m.cpu.reg_read(UC_ARM_REG_BASEPRI) == 128
        m.call("fitness_guard_leave", outer)
        assert m.cpu.reg_read(UC_ARM_REG_BASEPRI) == mask
        for status in (123, -19, -116, -5):
            calls.clear()
            m.put(original, 0xFEED)
            result = m.call(probe, original, status)
            assert result == ((-16 if mask else status) & 0xFFFFFFFF)
            assert m.word(original) == (0xFEED if mask else 128)
            assert calls == ([] if mask else ["fitness_guard_enter", "fitness_guard_leave"])
            assert m.cpu.reg_read(UC_ARM_REG_BASEPRI) == mask
    print("P67 v4 AP passed foreground memory guard, rejection of nested entry and balanced error exits")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
