"""Count UI operations on a deterministic ARM scroll trace, not hardware FPS."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
from run_motion_checks import MotionProbe


class Probe(MotionProbe):
    def gui(self, name, a, b, c, d):
        self.ops[name] += 1
        return super().gui(name, a, b, c, d)


def check(ap, build, baseline):
    r = json.loads((build / 'build-report.json').read_bytes())
    assert r['target_id'] == 'p67-3.101.043'
    assert hashlib.sha256(ap).hexdigest() == r['firmware_ap_sha256']
    p = Probe(ap, r['cube_intake']['packages'][0])
    p.ops = Counter()
    p.boot((build / 'chaos_core.ko').read_bytes())
    p.mount(1)
    about, = [node['parent'] for node in p.nodes.values() if node['text'] == '关于']
    body = p.nodes[about]['parent']
    def scroll(y):
        p.nodes[body].update(scroll_y=y, scroll_bottom=640-y)
        p.event(body, 12)

    scroll(0)
    track, = [h for h, n in p.nodes.items() if n['parent'] == body and n['flags'] & 0x40000]
    thumb, = [h for h, n in p.nodes.items() if n['parent'] == track]
    p.ops.clear()
    p.slide_writes.clear()
    frames = []
    for y in [*range(0, 673, 4), *range(672, -33, -4), *range(-32, 1, 4)]:
        for _ in range(2):  # burst of identical native samples
            scroll(y)
            frames.append([(p.nodes[h]['size'], p.nodes[h]['style'][7], p.nodes[h]['style'][8])
                           for h in (track, thumb)])
        p.frame()
    writes = sum(p.slide_writes.get(h, 0) for h in (track, thumb))
    digest = hashlib.sha256(json.dumps(frames).encode()).hexdigest()
    print('installer:', r['installer']['sha256'])
    print('events:', len(frames), 'indicator writes:', writes, 'geometry:', digest)
    print('UI calls:', dict(sorted(p.ops.items())))
    p.frame(700)
    assert p.nodes[track]['flags'] & 1
    # Separate pass with no repeated samples, fast flicks and overscroll.
    p.slide_writes.clear()
    scroll(0)
    p.slide_writes.clear()
    trace = [*range(1, 641), *range(690, -51, -10), *range(-49, 1)]
    unique = []
    for y in trace:
        scroll(y)
        unique.append((p.nodes[thumb]['size'], p.nodes[thumb]['style'][7], p.nodes[thumb]['style'][8]))
        p.frame()
    fast_digest = hashlib.sha256(json.dumps(unique).encode()).hexdigest()
    fast_writes = sum(p.slide_writes.get(h, 0) for h in (track, thumb))
    print('single samples:', len(trace), 'indicator writes:', fast_writes, 'geometry:', fast_digest)
    p.frame(700)
    p.milliseconds = 91_680_000
    p.tick(1000)
    p.ops.clear()
    for _ in range(10):
        p.milliseconds += 1000
        p.tick(1000)
    print('same-minute clock writes:', p.ops['lvx_label_set_text'])
    assert p.ops['lvx_label_set_text'] == (10 if baseline else 0)
    p.ops.clear()
    p.milliseconds += 60_000
    p.tick(1000)
    print('minute change clock writes:', p.ops['lvx_label_set_text'])
    assert p.ops['lvx_label_set_text'] == 1
    if not baseline:
        assert fast_digest == 'e3527e38c222d434d2b7b75bca77cbc1fd3aca6e89769ea01bacae21ead7f4bb'
        assert fast_writes < len(trace)
        assert writes < len(frames) // 2
        assert digest == 'bb0ce3f72159dff17b90946c181f669a7ad0635ba69973b27fd23b38e7994226'


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ap', type=Path)
    parser.add_argument('build', type=Path)
    parser.add_argument('--baseline', action='store_true')
    args = parser.parse_args()
    check(args.ap.read_bytes(), args.build, args.baseline)
