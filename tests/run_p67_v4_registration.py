"""Check v4 application and page registration, lookup and lifecycle dispatch."""
import argparse
from pathlib import Path

from unicorn.arm_const import UC_ARM_REG_R4, UC_ARM_REG_R5
from p67_v4_firmware import Firmware


def registry_model(m, node, pointers, lookup, record=None):
    """Model allocation, string, dictionary and notification leaves for eight pages."""
    trace = []
    allocations = []

    def allocate(size, *_):
        allocations.append(size)
        return {84: node, 40: pointers}[size]

    def fill(dest, byte, size, _):
        assert (dest, byte, size) in ((node, 0, 84), (pointers, 0, 40))
        m.cpu.mem_write(dest, bytes(size))
        return dest

    def copy(dest, source, size, _):
        assert (dest, size) == (node, 84)
        if record is not None:
            assert source == record
        m.cpu.mem_write(dest, m.read(source, size))
        return dest

    def duplicate(src, *_):
        assert src and src in (m.word(node + 12), m.word(node + 16))
        return src

    # Only the allocator, string, dictionary and notification leaves are
    # modeled. The AP links the app and all eight page records itself.
    m.model(0x0C596660, allocate)
    m.model(0x0CA57FD4, allocate)
    m.model(0x0C595E00, fill)
    m.model(0x0C596E18, fill)
    m.model(0x0C595E30, copy)
    m.model(0x0CA4E878, duplicate)
    m.model(0x0C913344, lambda capacity, *_: lookup if capacity == 10 else 0)
    m.model(0x0C9133C4, lambda table, key, value, _: trace.append((table, key, value)))
    m.model(0x0C8F7474, lambda event, key, *_: trace.append((event, key)))
    return allocations, trace


def verify(ap):
    m = Firmware(ap)
    registry = 0x200EB200
    sentinel = m.word(registry)
    assert sentinel == 0x200EB1A0
    m.put(sentinel, sentinel, sentinel)
    record, array, name, icon = 0x20004000, 0x20004100, 0x20004300, 0x20004380
    node, pointers, lookup = 0x20006000, 0x20006100, 0x20006200
    identifier = 0xCD
    pages = [0x20005000 + 0xB0 * i for i in range(8)]
    m.cpu.mem_write(name, b"chaos\0")
    m.cpu.mem_write(icon, b"chaos_icon.bin\0")
    m.put(record + 12, name, icon, identifier)
    m.put(record + 36, 0x20008101)
    m.put(record + 76, 0xE1, 0x12345678, 0xDEADBEEF)
    m.put(node + 84, 0xBABB1E)
    m.put(array, *pages)
    for i, page in enumerate(pages):
        label = 0x20004500 + 32 * i
        m.cpu.mem_write(label, f"page{i}\0".encode())
        m.put(page + 16, label, identifier << 16 | i)
        m.put(page + 168, 0xCE11)
    allocations, trace = registry_model(m, node, pointers, lookup, record)
    assert m.call("app_lookup", identifier) == 0
    m.call("app_install", record, array, len(pages))
    assert m.call("app_lookup", identifier) == node
    assert m.word(node + 60) == pointers and m.word(pointers) == len(pages)
    assert m.word(node + 36) == 0x20008101 and m.word(node + 76) == 0xE0
    assert m.word(node + 80) == 0x12345678 and m.word(node + 84) == 0xBABB1E
    assert trace[-1] == (28, name)
    assert m.read(node + 23, 2) == b"\x01\x01"
    for i, page in enumerate(pages):
        assert m.word(pointers + 8 + 4 * i) == m.call(0x0C8A38C0, identifier, i) == page
        assert trace[i] == (lookup, m.word(page + 16), page)
        assert m.word(page + 28) == m.word(page + 32) == 0x7FFFFFFF
        assert m.read(page + 45, 3) == bytes([4, 4, 2])
        assert m.word(page + 52) == 0x200EADE0 and m.word(page + 168) == 0xCE11
    assert m.call(0x0C8A38C0, identifier, len(pages)) == 0
    m.call("app_install", record, array, len(pages))
    assert allocations == [84, 40] and len(trace) == len(pages) + 2

    # Execute the native dispatcher slices with independent callback sentinels.
    trace.clear()
    page, root, data = pages[0], 0x20009200, 0x20009300
    m.put(page + 56, root)
    m.put(0x201168B0, data)
    for offset in (84, 88, 92, 96, 100, 104, 108, 112):
        dest = 0x20008000 + offset * 4
        m.put(page + offset, dest | 1)
        m.model(dest, lambda p, a, b, _, slot=offset: trace.append((slot, p, a, b)))
    m.model(0x0C597748, lambda obj, *_: trace.append(("delete", obj)))
    for start, end in ((0x0C869DB6, 0x0C869DC2), (0x0C8696E6, 0x0C8696F4),
                       (0x0C86976A, 0x0C869782), (0x0C869F1C, 0x0C869F36),
                       (0x0C86A91C, 0x0C86A934), (0x0C8697CA, 0x0C8697E2),
                       (0x0C869968, 0x0C869990)):
        m.cpu.reg_write(UC_ARM_REG_R4, page)
        m.cpu.reg_write(UC_ARM_REG_R5, page)
        m.call(start, end=end)
    assert trace[:2] == [(84, page, root, data), (88, page, root, data)]
    assert [row[:2] for row in trace[2:]] == [(slot, page) for slot in (100, 92, 104, 108, 112)] + [("delete", root)]
    assert m.word(page + 56) == 0 and m.read(page + 45, 1) == b"\x04"
    print("P67 v4 AP: 84-byte registration, 8 retained pages, duplicate rejection, lifecycle and root disposal passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
