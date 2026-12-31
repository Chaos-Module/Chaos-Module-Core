"""N67 application/media end-to-end scrolling, using the existing ARM UI model."""
import hashlib
import json
from pathlib import Path
import sys
from run_official_cube_checks import n67_ui_probe


def verify(ap, build):
    report = json.loads((build / 'build-report.json').read_text('utf8'))
    assert report['target_id'] == 'n67-3.1.190'
    assert hashlib.sha256(ap).hexdigest() == report['firmware_ap_sha256']
    packages = report['cube_intake']['packages']
    for ident, page, label, directory in (
            ('application_management', 0, '应用目录', '/data/quickapp/app'),
            ('screen_capture', 3, '媒体目录', '/data/chaos/media')):
        m = n67_ui_probe(ap, packages, build)
        m.worker_instruction_budget = 60_000_000
        pkg = next(p for p in packages if p['id'] == ident)
        asset = pkg['bundled_asset']
        m.files[report['core_asset_directory'] + '/' + asset] = (build / 'assets' / asset).read_bytes()
        assert m.advance() == 1_000_000
        m.tick(150)
        assert m.advance() == 1_000_000
        m.tick(150)
        m.directories.update({directory.rsplit("/", 1)[0], directory})
        names = ['chaos-%02d.png' % i for i in range(43)]
        for name in names:
            m.files[directory + '/' + name] = b'not an image'
        m.mount(0)
        for _ in range(4):
            m.milliseconds += 200
            m.tick(150)
        if page:
            m.call(m.words(m.pages[0]+88)[0], m.pages[0])
            m.mount(page)
        def labels():
            return {n['text'].replace('\n', '') for n in m.nodes.values() if n['text']}
        assert label in labels(), labels()
        m.select(label)
        m.frame(4000)
        m.tick(150)
        m.frame(4000)
        def rows():
            return {n['text']: n['parent'] for n in m.nodes.values() if n['text'] in names}
        assert sorted(rows()) == names[:16], labels()
        obj = rows()[names[0]]
        while m.nodes[obj].get('scroll_dir') != 12:
            obj = m.nodes[obj]['parent']
        viewport = m.nodes[obj]
        for offset in (8, 16, 24, 32, 24, 16, 8, 0):
            old = rows()
            down = offset > names.index(min(old))
            viewport.update(scroll_y=1800 if down else 10, scroll_bottom=10 if down else 1800)
            m.event(obj, 11)
            assert old == rows()
            m.frame()
            current = rows()
            assert sorted(current) == names[offset:offset+16], (offset, sorted(current))
            common = old.keys() & current.keys()
            assert len(common) == 8 and all(old[k] == current[k] for k in common)
            assert not {'上一页','下一页'} & labels() and not m.handles
        print('N67:', label, '43 rows, 8 edge crossings, overlap retained, no handle leaks')


if __name__ == '__main__':
    verify(Path(sys.argv[1]).read_bytes(), Path(sys.argv[2]))
