# Native About — n67-3.1.190

Identity: profile.toml AP SHA-256; no cross-target fallback.
Descriptor 0x200A5070, app0x16/page0x1B.
Exact AP initialized descriptor at file offset 0x75FB3C:
on_create +72=0x0C2D6515 (page,root,data),
on_signal +48=0x0C2D3525 (page,event,data,extra).
Native signal0x12 repopulates translated labels. Override calls stock first,
then copies values with native label_set_text. Signal reapply requires live root.
Callbacks and descriptor app/page are checked before installing; owner-scoped
remove restores a callback only while its current value is our replacement.
No module string pointer or native label handle is retained across callbacks.

Label slots: see symbols/about.toml; original create/update label stores were
independently disassembled. N67 layout base0x200CD088, content+4, name+0x10, model+0x18,
version+0x28, last label+0x44. No native branding field. Existing native scroll
content receives a shared InfoCard below last label: int16 LVGL8 coordinates
object+22(top)/+26(bottom), y=last.bottom-content.top+20, checked0..4096.

run_settings_cube_checks executes real Core overrides against modeled labels
and verifies original descriptor words from this AP, config restore, language
reapply, and callback restoration. Physical About layout/locale and maximum
custom text remain device acceptance; no property or firmware identity changes.
