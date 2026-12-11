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

2026-12-12: use shared label fitting (object width304/wrap284, conservative
32px advances, 42px line height +8px bottom padding), retaining native font and
click handlers. Then replay the relative-flow topology independently recovered
from the original AP, not accumulated coordinate deltas. Native labels are
borrowed only during the callback; no handles survive page recreation.
Original C54D2D4..4AC: name title/value offsets0C/10 from20111C20;
subsequent group title offsets14,2C,24,1C,44, each value at title+4.
Native align_to C588EF1 gets align14, x0, y20 for next title/y0 for value.
run_about_layout_firmware_checks executes those original field-population
instructions with translation/text/style/alignment leaves explicitly modeled.
run_settings_cube_checks then executes our Core fitting and reflow for long and
short strings. This is host/ARM validation, not physical layout acceptance.
