# SPDX-License-Identifier: Apache-2.0
"""Load a selection of approved ARM Cubes and interact with the More page."""
import hashlib

from run_official_cube_checks import MultiCubeProbe


class ToolsProbe(MultiCubeProbe):
    def request(self, ident, key="load_request"):
        pkg = self.catalog[ident]
        self.files[pkg[key].encode()] = b"1"
        assert self.advance() == 1_000_000
        self.tick(150)
        assert self.advance() == 1_000_000
        expect = b"active\n" if key == "load_request" else b"disabled\n"
        assert self.files[pkg["load_result"].encode()] == expect

    def mount_tools(self, build, packages, modules, *, page=3):
        self.directories.add(b"/data/chaos")
        self.catalog = {pkg["id"]: pkg for pkg in packages}
        self.boot((build / "chaos_core.ko").read_bytes())
        for ident in modules:
            pkg = self.catalog[ident]
            body = (build / pkg["artifact"]).read_bytes()
            assert hashlib.sha256(body).hexdigest() == pkg["package_sha256"]
            self.files[pkg["inbox"].encode()] = body
        assert self.advance() == 1_000_000
        for ident in modules:
            self.request(ident)
        self.tick(150)  # Return from the last worker poll to the UI task.
        self.root = self.mount(page)

    def under(self, handle):
        while handle in self.nodes:
            if self.nodes[handle]["flags"] & 1:
                return False
            if handle == self.root:
                return True
            handle = self.nodes[handle]["parent"]
        return False

    def cards(self, name):
        result = [n["parent"] for h, n in self.nodes.items()
                  if self.under(h) and n["text"].replace("\n", "") == name]
        return sorted(result, key=lambda h: self.nodes[h]["style"].get(8, 0))

    def card(self, name, pos=0):
        rows = self.cards(name)
        assert len(rows) > pos, (name, [n["text"] for h, n in self.nodes.items()
                                         if n["text"] and self.under(h)])
        return rows[pos]

    def settle(self):
        self.tick(150)
        self.frame(4000)
        self.frame(4000)

    def tap(self, h):
        self.click(h)
        self.settle()
