#!/usr/bin/env bash
# Uses the window program named by the arguments as a person would, under an X server without OpenGL:
# types numbers and dates the Indonesian way, saves, reopens, changes a cell and checks the files.
set -euo pipefail
export LANG=id_ID.UTF-8
dir=$(mktemp -d)
cd "$dir"
"$@" &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; rm -rf "$dir"' EXIT
win=$(timeout 60 xdotool search --sync --onlyvisible --name 'Ruztpi GridCraft' | head -n1)
xdotool windowfocus --sync "$win"

# The task bar finds the menu entry by the class and shows the icon of the window.
xprop -id "$win" WM_CLASS | grep -F '"ruztpi-gridcraft"'
[[ $(xprop -id "$win" -notype 32c _NET_WM_ICON | wc -c) -gt 1000 ]]

saved() { # file
  for _ in {1..200}; do
    if [[ -s $1 ]]; then return; fi
    sleep 0.1
  done
  echo "$1 was not saved" >&2
  if [[ -n ${X11_PREVIEW:-} ]]; then import -window "$win" "$X11_PREVIEW"; fi
  exit 1
}
enter() { xdotool type --delay 8 -- "$1"; xdotool key Return; }

for text in Barang Beras Gula '=SUM(1;2)'; do enter "$text"; done
xdotool key ctrl+Home Right
for text in Harga 12500,5 'Rp 17.000' '=SUM(B2:B3)' 25/12/2026; do enter "$text"; done
xdotool key ctrl+s
enter pertama.xlsx
saved pertama.xlsx
xdotool key ctrl+w ctrl+o
enter pertama.xlsx
xdotool key ctrl+Home Down Right
enter 10000,25
xdotool key F12
xdotool key ctrl+a
enter kedua.csv
saved kedua.csv
python3 - <<'PY'
from xml.etree import ElementTree as ET
from zipfile import ZipFile
m = '{http://schemas.openxmlformats.org/spreadsheetml/2006/main}'
with ZipFile('pertama.xlsx') as book:
    root = ET.fromstring(book.read('xl/worksheets/sheet1.xml'))
cells = {c.get('r'): (c.findtext(m + 'f'), c.findtext(m + 'v')) for c in root.iter(m + 'c')}
assert cells['B2'] == (None, '12500.5'), cells
assert cells['B3'] == (None, '17000'), cells
assert cells['B4'] == ('SUM(B2:B3)', '29500.5'), cells
assert cells['B5'] == (None, '46381'), cells
assert cells['A4'] == ('SUM(1,2)', '3'), cells
text = open('kedua.csv', encoding='utf-8-sig').read()
assert '10000.25' in text and '27000.25' in text, text
print('The reopened workbook recalculated and both files are right')
PY
if [[ -n ${X11_PREVIEW:-} ]]; then import -window "$win" "$X11_PREVIEW"; fi
grep -E '^Vm(RSS|HWM):' "/proc/$pid/status"
