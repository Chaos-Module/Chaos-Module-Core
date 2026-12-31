"""N67 UI-only ARM regression: open before the worker, with and without assets."""
from pathlib import Path
from hashlib import sha256
import json
import sys
from run_official_cube_checks import n67_ui_probe


def first_consent(ap, report, build):
    packages = report['cube_intake']['packages']
    m = n67_ui_probe(ap, packages, build, first_run=True)
    m.worker_instruction_budget = 60_000_000
    for pkg in packages:
        if pkg['id'] in {'brightness', 'screen_cover', 'date_settings'}:
            asset = pkg['bundled_asset']
            m.files[report['core_asset_directory'] + '/' + asset] = (build / 'assets' / asset).read_bytes()
    m.mount(0)
    def labels():
        return {n['text'] for n in m.nodes.values() if n['text']}
    assert '用户协议' in labels() and '更多' not in labels(), labels()
    assert m.advance() == 1_000_000
    m.tick(150)
    assert '已阅读并同意' not in labels() and '/data/chaos/agreement.cfg' not in m.files
    handle, = [h for h, n in m.nodes.items() if n.get('scroll_dir') == 12]
    m.nodes[handle].update(scroll_y=4200, scroll_bottom=0)
    m.event(handle, 11)
    assert '已阅读并同意' in labels(), labels()
    m.select('已阅读并同意')
    samples = []
    for _ in range(10):
        assert m.advance() == 1_000_000
        m.milliseconds += 200
        m.tick(150)
        samples.extend(x for x in labels() if x.endswith('%'))
        if '更多' in labels():
            break
    assert '100%' in samples and '更多' in labels() and '用户协议' not in labels(), (samples, labels())
    assert len(m.files['/data/chaos/agreement.cfg']) == 32
    print('N67 first run: consent ->', samples, '-> home')


def verify(ap, build):
    report = json.loads((build / 'build-report.json').read_text('utf8'))
    assert report['target_id'] == 'n67-3.1.190'
    assert sha256(ap).hexdigest() == report['firmware_ap_sha256']
    packages = report['cube_intake']['packages']
    first_consent(ap, report, build)
    cases = (set(), {'brightness', 'screen_cover'}, {p['id'] for p in packages})
    for selected in cases:
        m = n67_ui_probe(ap, packages, build)
        m.worker_instruction_budget = max(60_000_000, sum(p['size_bytes'] for p in packages if p['id'] in selected) * 200)
        for pkg in packages:
            if pkg['id'] in selected:
                asset = pkg['bundled_asset']
                body = (build / 'assets' / asset).read_bytes()
                assert sha256(body).hexdigest() == pkg['package_sha256']
                m.files[report['core_asset_directory'] + '/' + asset] = body
        m.mount(0)
        def labels():
            return {n['text'] for n in m.nodes.values() if n['text']}
        assert '0%' in labels() and '更多' not in labels(), labels()
        bars = {h for h, n in m.nodes.items() if n['kind'] == 'lv_bar_create'}
        assert len(bars) == 1
        samples = []
        for _ in range(len(selected) + 8):
            assert m.advance() == 1_000_000
            m.milliseconds += 200
            m.tick(150)
            samples.append(sorted(x for x in labels() if x.endswith('%')))
            if '更多' in labels():
                break
        assert '更多' in labels() and bars.isdisjoint(m.nodes), (labels(), samples)
        if selected:
            assert any('100%' in values for values in samples), samples
            status = m.files['/data/chaos/cube.status']
            assert all((ident + ' active').encode() in status for ident in selected)
        else:
            assert len(samples) == 1, samples
        print('N67 early mount:', len(selected), samples, 'home ready', flush=True)
        if len(selected) > 2:
            values = [int(s[0][:-1]) for s in samples if len(s) == 1 and s[0][:-1].isdigit()]
            assert sorted(values) == values and any(0 < x < 100 for x in values), samples


if __name__ == '__main__':
    verify(Path(sys.argv[1]).read_bytes(), Path(sys.argv[2]))
