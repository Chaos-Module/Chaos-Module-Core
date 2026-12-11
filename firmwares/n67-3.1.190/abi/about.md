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
version+0x28, last text+0x44; trailing native menu+0x48 (native_about_last_slot). No native branding field. Existing native scroll
content receives a shared InfoCard below last label: int16 LVGL8 coordinates
object+22(top)/+26(bottom), y=footer.bottom-content.top+20, checked0..4096.

run_settings_cube_checks executes real Core overrides against modeled labels
and verifies original descriptor words from this AP, config restore, language
reapply, and callback restoration. Physical About layout/locale and maximum
custom text remain device acceptance; no property or firmware identity changes.

2026-12-12: use shared label fitting (object width304/wrap284, conservative
32px advances, 42px line height +8px bottom padding), retaining native font and
click handlers. Then replay the relative-flow topology independently recovered
from the original AP, not accumulated coordinate deltas. Native labels are
borrowed only during the callback; no handles survive page recreation.
Original C2CFDAE..EF4: title/value0C/10 from200CD088; subsequent title
offsets14,1C,24,30,40, each value at title+4; align_to C23C8B9 gets align13,
x0, title gap15/value gap5. Final native menu+48 uses align14/gap15; it must
also move before appending branding. Synchronize it with C23C881 (called by
native align_to at C23C8C8) before reading int16 y coordinates. The previous
last-slot+44 pointed at the last text, which could overlap the native menu.
run_about_layout_firmware_checks executes those original field-population
instructions with translation/text/style/alignment leaves explicitly modeled.
run_settings_cube_checks then executes our Core fitting and reflow for long and
short strings. This is host/ARM validation, not physical layout acceptance.
