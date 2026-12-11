# Native About — p67-3.101.043

Identity: profile.toml AP SHA-256; no cross-target fallback.
Descriptor 0x200D2030, app0x16/page0x18.
Exact AP initialized descriptor at file offset 0xD0E6A8:
on_create +76=0x0C54D635 (page,root,data),
on_signal +52=0x0C54D5A1 (page,event,data,extra).
Native signal0x12 repopulates translated labels. Override calls stock first,
then copies values with native label_set_text. Signal reapply requires live root.
Callbacks and descriptor app/page are checked before installing; owner-scoped
remove restores a callback only while its current value is our replacement.
No module string pointer or native label handle is retained across callbacks.

Label slots: see symbols/about.toml; original create/update label stores were
independently disassembled. P67 name0x20111C30/model0x20111C38/version0x20111C48/system0x20111C50.

run_settings_cube_checks executes real Core overrides against modeled labels
and verifies original descriptor words from this AP, config restore, language
reapply, and callback restoration. Physical About layout/locale and maximum
custom text remain device acceptance; no property or firmware identity changes.
