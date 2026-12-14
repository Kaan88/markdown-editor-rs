#!/usr/bin/env bash
# Renders mdedit's screenshot set with --shot into the directory given as the only argument.
# Run it twice into two directories and compare: every PNG must be byte-identical.
#
#   tests/shots.sh target/shots/a
#
# Needs a release build (cargo build --release -p mdedit). The large files are made under
# target/data on the first run and never committed. Every shot uses --no-session, so the user's
# session is neither read nor written. isolated.sh gives each shot its own scratch environment.
# Set SHOTS_PARTS_ONLY=1 for the filing review, reports and run dialogs, or
# SHOTS_PARTS_KEEP_ONLY=1 for keeping a part in the source, or
# SHOTS_FILE_NAMES_ONLY=1 for the title-based Copy and Move plans.

set -euo pipefail

out="${1:?usage: tests/shots.sh <output-dir> | --list}"
list=false
if [ "$out" = --list ]; then list=true; fi
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
t="${CARGO_TARGET_DIR:-target}"
exe="$t/release/mdedit.exe"
[ -x "$exe" ] || exe="$t/release/mdedit"
fx="fixtures"
data="target/data"
if ! "$list"; then mkdir -p "$out" "$data"; fi

py=python
command -v "$py" >/dev/null 2>&1 || py=python3

shot() {
    local name="$1"
    shift
    if "$list"; then
        printf '%s\n' "$name"
        return
    fi
    # The scale is pinned, so the system's display scale cannot change the pictures; a shot
    # that asks for its own --scale comes later on the line and wins.
    bash tests/isolated.sh "$exe" --no-session --behind --scale 1.0 --shot "$out/$name.png" "$@"
}

file_name_shots() {
    local th suffix name
    for th in light dark; do
        suffix=""
        [ "$th" = dark ] && suffix="-dark"
        for name in names names-taken names-edit names-renamed names-changed names-long-path \
            names-untitled-edit names-wide-title names-with names-copy-stopped; do
            shot "task-files-$name$suffix" "--$th" --size 1280x800 --task-demo "files-$name"
            shot "task-files-$name-520$suffix" "--$th" --size 520x600 --task-demo "files-$name"
        done
    done
}

if [ "${SHOTS_FILE_NAMES_ONLY:-0}" = 1 ]; then
    file_name_shots
    exit 0
fi

parts_keep_shots() {
    local th size suffix
    for th in light dark; do
        for size in 1280x800 520x600; do
            suffix=""
            if [ "$size" = "520x600" ]; then suffix="-520"; fi
            shot "parts-review-keep$suffix-$th" "--$th" --size "$size" --task-demo parts-review-keep
            shot "parts-review-keep-menu-off$suffix-$th" "--$th" --size "$size" --task-demo parts-review-keep-menu-off
            shot "parts-review-keep-menu$suffix-$th" "--$th" --size "$size" --task-demo parts-review-keep-menu
            shot "parts-report-keep-new$suffix-$th" "--$th" --size "$size" --task-demo parts-report-keep-new
        done
    done
}

if [ "${SHOTS_PARTS_KEEP_ONLY:-0}" = 1 ]; then
    parts_keep_shots
    exit
fi

parts_review_shots() {
    parts_keep_shots
    local th name size suffix
    for th in light dark; do
        for name in parts-review parts-review-source parts-review-nothing parts-review-heading-off \
            parts-review-rename parts-review-rename-menu parts-review-headings; do
            shot "$name-$th" "--$th" --size 1280x800 --task-demo "$name"
        done
        shot "parts-review-min-$th" "--$th" --size 800x560 --task-demo parts-review-min
        shot "parts-review-520-$th" "--$th" --size 520x600 --task-demo parts-review-520
        shot "parts-review-520-changes-$th" "--$th" --size 520x600 --task-demo parts-review-520-changes
        # File its parts makes new notes (ai-tasks-next-plan 3.5): a new note selected, a name the
        # folder has refused on its row, a new note unticked, F2 renaming one, a rename to a taken
        # name refused, and the 520 px form.
        for name in parts-review-new parts-review-new-clash parts-review-new-off \
            parts-review-new-rename parts-review-new-taken; do
            shot "$name-$th" "--$th" --size 1280x800 --task-demo "$name"
        done
        shot "parts-review-new-520-$th" "--$th" --size 520x600 --task-demo parts-review-new-520
        # "Put in…" on a part: its row menu, the list of places, the title field of "New note…", a
        # name refused there, and the card after a move; the list and the move at 520 px.
        for name in parts-review-new-put-menu parts-review-new-put-list parts-review-new-put-field \
            parts-review-new-put-taken parts-review-new-put-moved parts-review-new-put-list-duplicates \
            parts-review-new-put-limit parts-review-put-named; do
            shot "$name-$th" "--$th" --size 1280x800 --task-demo "$name"
        done
        for name in parts-review-new-put-list-520 parts-review-new-put-moved-520; do
            shot "$name-$th" "--$th" --size 520x600 --task-demo "$name"
        done
        for size in 1280x800 520x600; do
            suffix=""
            if [ "$size" = "520x600" ]; then suffix="-520"; fi
            for name in parts-review-changed parts-report parts-report-failed parts-report-none \
                parts-report-record-failed parts-undone parts-undo-refused parts-report-new \
                parts-undo-new parts-undone-new; do
                shot "$name$suffix-$th" "--$th" --size "$size" --task-demo "$name"
            done
            for name in runs-parts runs-undo-parts runs-undo-parts-kept; do
                shot "$name$suffix-$th" "--$th" --size "$size" --dialog "$name"
            done
        done
        for name in parts-report-link-record-failed-new parts-undone-record-failed-new parts-undo-permanent-new parts-undo-unread-later-new \
            parts-undo-dirty-held-new parts-undo-lost-record-new; do
            shot "$name-$th" "--$th" --size 1280x800 --task-demo "$name"
        done
    done
}

if [ "${SHOTS_PARTS_ONLY:-0}" = 1 ]; then
    parts_review_shots
    exit
fi

file_name_shots

# Large inputs, made once.
if ! "$list"; then
if [ ! -f "$data/100mb.txt" ]; then
    cargo run --release -q -p mdedit-core --example gen -- lines 100 "$data/100mb.txt"
fi
if [ ! -f "$data/1mb-line.txt" ]; then
    cargo run --release -q -p mdedit-core --example gen -- long 1 "$data/1mb-line.txt"
fi
if [ ! -f "$data/50k.rs" ]; then
    # sample.rs repeated until exactly 50,000 lines.
    "$py" - "$fx/sample.rs" "$data/50k.rs" <<'EOF'
import sys
src = open(sys.argv[1], encoding="utf-8").read().splitlines()
lines = []
while len(lines) < 50000:
    lines.extend(src)
open(sys.argv[2], "w", encoding="utf-8", newline="\n").write("\n".join(lines[:50000]) + "\n")
EOF
fi

# 40 short lines and one long one, for the bottom of a text with the horizontal bar showing.
if [ ! -f "$data/nowrap-last.txt" ]; then
    "$py" - "$data/nowrap-last.txt" <<'EOF'
import sys
lines = ["line %d" % i for i in range(1, 40)]
lines[4] = "a long line, longer than the window, so the horizontal bar shows " + "word " * 60
lines.append("the last line, clear of the horizontal bar")
open(sys.argv[1], "w", encoding="utf-8", newline="\n").write("\n".join(lines) + "\n")
EOF
fi

# One line of minified JavaScript over 5,000 characters, for its colours past code's old limit.
if [ ! -f "$data/long-line.js" ]; then
    "$py" - "$data/long-line.js" <<'EOF'
import sys
parts = []
k = 0
while len("".join(parts)) < 5200:
    parts.append('var a%d=function(b,c){return b+c*%d};if(x>%d){y="s%d t"}else{y=null};/*c%d*/' % (k, k, k, k, k))
    k += 1
open(sys.argv[1], "w", encoding="utf-8", newline="\n").write("".join(parts) + "\n")
EOF
fi

# Markdown lines over the old limit of 200 characters: one of 210, as the owner's report, with
# markup across the 200th character, and one of 500.
if [ ! -f "$data/long-lines.md" ]; then
    "$py" - "$data/long-lines.md" <<'EOF'
import sys
head = ("A paragraph on one line, as many notes are: **bold words**, a [link](https://example.com/notes) "
        "and `inline code` early on, then plain prose to the old limit, ")
tail = "then **bold** `code`."
first = head + ("and so on " * 10)[:210 - len(head) - len(tail)] + tail
second = "A second, longer line: " + " ".join(
    "word%d **strong%d** `c%d` [l%d](u%d)" % (i, i, i, i, i) for i in range(14)) + " and the end."
text = "\n\n".join(["# Long lines keep their colours", first,
                   "A short line with **bold** and `code`, as before.", second,
                   "## After them", "- a list item with *emphasis*"]) + "\n"
open(sys.argv[1], "w", encoding="utf-8", newline="\n").write(text)
EOF
fi
fi

parts_review_shots
shot rs-light --light "$fx/sample.rs"
shot files-keyboard-focus-light --light --files --folder "$fx" --pane-focus --motion-clock 40 "$fx/cjk.txt"
shot files-keyboard-focus-dark --dark --files --folder "$fx" --pane-focus --motion-clock 40 "$fx/cjk.txt"
shot functions-keyboard-focus-light --light --outline --pane-focus --motion-clock 40 "$fx/sample.rs"
shot functions-keyboard-focus-dark --dark --outline --pane-focus --motion-clock 40 "$fx/sample.rs"
shot files-keyboard-empty-light --light --files --pane-focus --motion-clock 40 --new
shot files-keyboard-empty-dark --dark --files --pane-focus --motion-clock 40 --new
shot functions-keyboard-empty-light --light --outline --pane-focus --motion-clock 40 --new
shot functions-keyboard-empty-dark --dark --outline --pane-focus --motion-clock 40 --new
shot rs-dark --dark "$fx/sample.rs"
shot md-light --light "$fx/sample.md"
shot toml-dark --dark "$fx/sample.toml"
shot py-light --light "$fx/sample.py"
shot empty-light --light
shot empty-dark --dark
shot utf16le --light "$fx/utf16le.txt"
shot utf16be --dark "$fx/utf16be.txt"
shot cp1254 --light "$fx/cp1254.txt"
shot mixed --light "$fx/mixed.txt"
shot tabs-controls --light "$fx/tabs-controls.txt"
shot invalid-utf16 --light "$fx/invalid-utf16.txt"
shot cjk --light "$fx/cjk.txt"
shot rs50k-goto --dark --goto 40000 "$data/50k.rs"
shot big-goto --light --goto 1000000 "$data/100mb.txt"
shot long-hscroll --light --hscroll 400000 "$data/1mb-line.txt"
shot select --light --select 3:5-12:10 "$fx/sample.rs"
shot column --light --select-column 3:5-12:14 "$fx/sample.rs"
shot column-dark --dark --select-column 3:5-12:14 "$fx/sample.rs"
shot column-cjk --light --select-column 1:3-5:9 "$fx/cjk.txt"
shot find --light --find self "$fx/sample.rs"
shot find-dark --dark --find ring "$fx/sample.rs"
shot menu-main --light --menu main "$fx/sample.rs"
# The main menu half way into its entrance (--menu-fade-ms, a shot's clock): faded and dropped.
shot menu-main-fade --light --menu main --menu-fade-ms 40 "$fx/sample.rs"
shot menu-main-fade-dark --dark --menu main --menu-fade-ms 40 "$fx/sample.rs"
# Toasts (--toast, a confirmation each; --motion-ms, the last one part way in): one at rest; one
# 50 ms into its entrance (faded, below its place); a second 200 ms in — the first has lifted out
# of its way and the second is part way in under it; two at rest; the first confirmed again, which
# moves it to the bottom instead of standing twice; three in a short window, where the one that
# would reach above the page is left out.
shot toast-light --light --toast "File path copied" "$fx/sample.rs"
shot toast-dark --dark --toast "File path copied" "$fx/sample.rs"
shot toast-rising-light --light --toast "File path copied" --motion-ms 50 "$fx/sample.rs"
shot toast-rising-dark --dark --toast "File path copied" --motion-ms 50 "$fx/sample.rs"
shot toasts-stacking-light --light --toast "File path copied" --toast "Image saved as a.png" --motion-ms 200 "$fx/sample.rs"
shot toasts-stacking-dark --dark --toast "File path copied" --toast "Image saved as a.png" --motion-ms 200 "$fx/sample.rs"
shot toasts-stacked-light --light --toast "File path copied" --toast "Image saved as a.png" "$fx/sample.rs"
shot toasts-stacked-dark --dark --toast "File path copied" --toast "Image saved as a.png" "$fx/sample.rs"
shot toast-repeated-light --light --toast "File path copied" --toast "Image saved as a.png" --toast "File path copied" "$fx/sample.rs"
shot toast-repeated-dark --dark --toast "File path copied" --toast "Image saved as a.png" --toast "File path copied" "$fx/sample.rs"
# The newest confirmed again, 0 ms after: it keeps its own toast at rest instead of being taken
# out and coming in again (which would leave nothing there for this frame).
shot toast-repeat-newest-light --light --toast "File path copied" --toast "Image saved as a.png" --toast "Image saved as a.png" --motion-ms 0 "$fx/sample.rs"
shot toast-repeat-newest-dark --dark --toast "File path copied" --toast "Image saved as a.png" --toast "Image saved as a.png" --motion-ms 0 "$fx/sample.rs"
# A failure has a warning glyph, a confirmation a tick ("!" starts a failure).
shot toast-failed-light --light --toast "File path copied" --toast "!Could not copy to the clipboard" "$fx/sample.rs"
shot toast-failed-dark --dark --toast "File path copied" --toast "!Could not copy to the clipboard" "$fx/sample.rs"
for theme in light dark; do
    shot "paste-image-convert-$theme" "--$theme" --toast '!The clipboard image could not be converted.' "$fx/sample.rs"
    shot "paste-image-position-$theme" "--$theme" --toast '!The editing position changed before the image was ready.' "$fx/sample.rs"
    shot "paste-image-task-$theme" "--$theme" --toast '!The task changed before the image was ready.' "$fx/sample.rs"
done
shot toasts-short-light --light --size 520x220 --toast "Path copied" --toast "File path copied" --toast "Image saved as a.png" "$fx/sample.rs"
shot toasts-short-dark --dark --size 520x220 --toast "Path copied" --toast "File path copied" --toast "Image saved as a.png" "$fx/sample.rs"
shot menu-recent --light --menu recent "$fx/sample.rs" "$fx/sample.md" "$fx/sample.toml"
shot menu-tab --dark --menu tab "$fx/sample.rs" "$fx/sample.md"
shot menu-text --light --select 9:1-10:20 --menu text "$fx/sample.rs"
shot menu-text-dark --dark --select 9:1-10:20 --menu text "$fx/sample.rs"
# Frosted menus (D-320): the text menu over the code at scale 1.5, in both themes (every menu
# shot above and below is frosted too).
shot menu-text-150 --light --scale 1.5 --select 9:1-10:20 --menu text "$fx/sample.rs"
shot menu-text-150-dark --dark --scale 1.5 --select 9:1-10:20 --menu text "$fx/sample.rs"
shot menu-tab-light --light --menu tab "$fx/sample.rs" "$fx/sample.md"
# The bar's menus hang from their buttons, drawn as their tab (D-321): the main menu in a window
# tall enough for it to hang under "⋯" (at 800 px it is pushed up over the bar and drawn apart,
# as menu-main shows), at scale 1, 1.25 and 1.5, where the menu's edge must stay on the button's,
# in both themes; menu-recent, preview-menu and bar-ai-menu show the others.
shot menu-main-joined --light --size 1280x1000 --menu main "$fx/sample.rs"
shot menu-main-joined-dark --dark --size 1280x1000 --menu main "$fx/sample.rs"
shot menu-main-joined-125 --light --size 1280x1000 --scale 1.25 --menu main "$fx/sample.rs"
shot menu-main-joined-125-dark --dark --size 1280x1000 --scale 1.25 --menu main "$fx/sample.rs"
shot menu-main-joined-150 --light --size 1280x1000 --scale 1.5 --menu main "$fx/sample.rs"
shot menu-main-joined-150-dark --dark --size 1280x1000 --scale 1.5 --menu main "$fx/sample.rs"
shot menu-text-lines --light --select 9:1-10:20 --menu text-lines "$fx/sample.rs"
shot menu-text-lines-dark --dark --select 9:1-10:20 --menu text-lines "$fx/sample.rs"
shot menu-text-convert --light --select 9:1-10:20 --menu text-convert "$fx/sample.rs"
shot menu-text-convert-dark --dark --select 9:1-10:20 --menu text-convert "$fx/sample.rs"
shot menu-text-markdown --light --select 3:1-3:30 --menu text-markdown "$fx/sample.md"
shot menu-text-markdown-dark --dark --select 3:1-3:30 --menu text-markdown "$fx/sample.md"
shot menu-text-lines-left --light --select 9:1-10:20 --menu text-lines --menu-at 0.0 "$fx/sample.rs"
shot menu-text-lines-mid --light --select 9:1-10:20 --menu text-lines --menu-at 0.45 "$fx/sample.rs"
shot menu-text-lines-right --light --select 9:1-10:20 --menu text-lines --menu-at 0.97 "$fx/sample.rs"
shot menu-text-convert-left --light --select 9:1-10:20 --menu text-convert --menu-at 0.0 "$fx/sample.rs"
shot menu-text-convert-mid --light --select 9:1-10:20 --menu text-convert --menu-at 0.45 "$fx/sample.rs"
shot menu-text-convert-right --light --select 9:1-10:20 --menu text-convert --menu-at 0.97 "$fx/sample.rs"
shot menu-text-markdown-left --light --select 3:1-3:30 --menu text-markdown --menu-at 0.0 "$fx/sample.md"
shot menu-text-markdown-mid --light --select 3:1-3:30 --menu text-markdown --menu-at 0.45 "$fx/sample.md"
shot menu-text-markdown-right --light --select 3:1-3:30 --menu text-markdown --menu-at 0.97 "$fx/sample.md"
shot menu-text-md --light --select 3:1-3:30 --menu text "$fx/sample.md"
shot table-md --light --goto 6:4 "$fx/table.md"
shot table-md-dark --dark --goto 7:12 "$fx/table.md"
shot menu-text-markdown-table --light --goto 6:4 --menu text-markdown "$fx/table.md"
shot menu-text-markdown-table-dark --dark --goto 6:4 --menu text-markdown "$fx/table.md"
shot menu-find --light --find ring --menu find "$fx/sample.rs"
shot replace --light --find self --whole-word --replace this "$fx/sample.rs"
shot replace-dark --dark --find '(\w+)_(\w+)' --regex --match-case --replace '$2_$1' "$fx/sample.rs"
shot replace-bad-pattern --light --find '(self' --regex --replace x "$fx/sample.rs"
shot replace-narrow --light --size 520x600 --find self --replace this "$fx/sample.rs"
shot replace-selection --light --select 27:1-33:1 --find self --replace this "$fx/sample.rs"
shot replace-selection-dark --dark --select 27:1-33:1 --find self --replace this "$fx/sample.rs"
shot replace-selection-none --light --select 8:1-16:1 --find self --replace this "$fx/sample.rs"
shot typing-pairs --light --goto 8:1 --type-keys 'let v = vec![(1, "a' "$fx/sample.rs"
shot typing-pairs-dark --dark --goto 8:1 --type-keys 'let v = vec![(1, "a' "$fx/sample.rs"
shot typing-enter-block --light --goto 8:1 --type-keys $'fn f() {\n' "$fx/sample.rs"
shot zoom --light --zoom 150 --goto 30:9 "$fx/sample.rs"
shot bracket --light --goto 17:41 "$fx/sample.rs"
shot twins-dark --dark --select 28:19-28:23 "$fx/sample.rs"
shot whitespace --light --whitespace "$fx/tabs-controls.txt"
shot wrap --light --wrap --size 700x600 "$fx/sample.md"
# Lines over the old limits keep their colours (D-315): a Markdown line of 210 characters and
# one of 500, and a line of code past its 4,000th character.
shot long-lines-md-light --light --wrap --size 900x500 "$data/long-lines.md"
shot long-lines-md-dark --dark --wrap --size 900x500 "$data/long-lines.md"
shot long-line-js-light --light --wrap --size 900x500 --goto 1:4200 "$data/long-line.js"
shot long-line-js-dark --dark --wrap --size 900x500 --goto 1:4200 "$data/long-line.js"
shot bookmarks --light --bookmark 3 --bookmark 12 --goto 12:1 "$fx/sample.rs"
shot fold --light --fold 10 --fold 27 --goto 5:1 "$fx/sample.rs"
shot fold-dark --dark --wrap --whitespace --size 520x600 --fold 10 --fold 17 "$fx/sample.rs"
shot results --light --find self --find-in-tabs "$fx/sample.rs" "$fx/sample.md"
shot results-dark --dark --find the --find-in-tabs "$fx/sample.md" "$fx/sample.rs"
shot results-focus --light --find self --find-in-tabs --results-focus "$fx/sample.rs" "$fx/sample.md"
shot results-scope --light --folder "$fx" --find the --find-in-files --results-kinds "*.md;*.txt" "$fx/sample.md"
shot outline --light --outline --goto 30:1 "$fx/sample.rs"
shot outline-dark --dark --outline "$fx/sample.md"
shot outline-md --light --outline --goto 20:1 "$fx/sample.md"
shot nowrap-last-line --light --size 700x400 --scroll 1000000 "$data/nowrap-last.txt"
shot nowrap-last-line-dark --dark --size 700x400 --scroll 1000000 "$data/nowrap-last.txt"
shot nowrap-mid-bar --light --size 700x400 --scroll 12 "$data/nowrap-last.txt"
shot nowrap-mid-bar-dark --dark --size 700x400 --scroll 12 "$data/nowrap-last.txt"
shot wrap-dark --dark --wrap --whitespace --size 520x600 --goto 12:40 "$fx/sample.rs"
shot whitespace-dark --dark --whitespace "$fx/mixed.txt"
shot menu-view --light --menu view "$fx/sample.rs"
shot menu-macro --light --menu macro "$fx/sample.rs"
shot menu-main-view --light --menu main-view "$fx/sample.rs"
shot menu-cascade-entering-light --light --menu main-view --menu-fade-ms 40 "$fx/sample.rs"
shot menu-cascade-entering-dark --dark --menu main-view --menu-fade-ms 40 "$fx/sample.rs"
shot menu-main-macro-dark --dark --menu main-macro "$fx/sample.rs"
shot split --light --split --goto 12:5 "$fx/sample.rs" "$fx/sample.md"
shot split-dark --dark --split --wrap --size 900x600 "$fx/sample.md" "$fx/sample.rs"
shot minimap --light --minimap "$fx/sample.rs"
shot minimap-dark --dark --minimap "$fx/sample.md"
shot minimap-long --light --minimap --goto 25000 "$data/50k.rs"
shot minimap-fold --light --minimap --fold 10 --fold 27 --goto 5:1 "$fx/sample.rs"
shot minimap-split --dark --minimap --split --goto 12:5 "$fx/sample.rs" "$fx/sample.md"
shot minimap-marks --dark --minimap --select 9:1-14:3 --find self --bookmark 7 --bookmark 20 --goto 12:5 "$fx/sample.rs"
shot minimap-wrap --light --minimap --wrap --size 900x600 --goto 12:40 "$fx/sample.md"
shot minimap-scale-150 --light --minimap --scale 1.5 --find self "$fx/sample.rs"
shot menu-eol --light --menu eol "$fx/sample.rs"
shot menu-encoding --dark --menu encoding "$fx/sample.rs"
shot dialog-about --dark --dialog about "$fx/sample.rs"
shot dialog-shortcuts --light --dialog shortcuts "$fx/sample.rs"
shot dialog-recent --light --dialog recent "$fx/sample.rs" "$fx/sample.md" "$fx/cjk.txt"
shot hover-open --light --hover 46,63 "$fx/sample.rs"
# M-E, X3: a menu's hovered row fading (shared's `Menu::draw_in_animated`), the command palette
# popping in (`Palette::draw_presence`) and the update bar sliding into its strip
# (`notice::draw_sliding`), each 40 ms in on the shot's clock, in both themes.
shot menu-row-hover-light --light --menu main --hover 1150,397 --motion-clock 40 "$fx/sample.rs"
shot menu-row-hover-dark --dark --menu main --hover 1150,397 --motion-clock 40 "$fx/sample.rs"
shot palette-in-light --light --palette ">fold" --motion-clock 40 "$fx/sample.rs"
shot palette-in-dark --dark --palette ">fold" --motion-clock 40 "$fx/sample.rs"
shot update-sliding-light --light --update-bar available --motion-clock 40 "$fx/sample.rs"
shot update-sliding-dark --dark --update-bar available --motion-clock 40 "$fx/sample.rs"
shot crash-sliding-light --light --menu crash-bar --motion-clock 40 "$fx/sample.rs"
shot crash-sliding-dark --dark --menu crash-bar --motion-clock 40 "$fx/sample.rs"
shot stale-sliding-light --light --menu stale-bar --motion-clock 40 "$fx/sample.rs"
shot stale-sliding-dark --dark --menu stale-bar --motion-clock 40 "$fx/sample.rs"
shot rename-sliding-light --light --menu rename-bar --motion-clock 40 "$fx/sample.rs"
shot rename-sliding-dark --dark --menu rename-bar --motion-clock 40 "$fx/sample.rs"
# M-E, D4: the title row's hover fills fade (shared's `chrome::*_animated`): the Close button and
# a quiet tab part way in, on the shot's clock, in both themes.
shot title-hover-light --light --hover 1258,21 --hover-ms 40 "$fx/sample.rs"
shot title-hover-dark --dark --hover 1258,21 --hover-ms 40 "$fx/sample.rs"
shot tab-hover-light --light --hover 210,21 --hover-ms 40 "$fx/sample.md" "$fx/sample.rs"
shot tab-hover-dark --dark --hover 210,21 --hover-ms 40 "$fx/sample.md" "$fx/sample.rs"
# A tooltip part way into its fade (--tip-ms, on the shot's clock), in both themes: the Open
# button's tip, over a document.
# The same tip at rest: the label, then its shortcut greyed after it (Bubble::tip_shortcut).
shot tip-key-light --light --hover 46,63 "$fx/sample.rs"
shot tip-key-dark --dark --hover 46,63 "$fx/sample.rs"
shot tip-rising-light --light --hover 46,63 --tip-ms 90 "$fx/sample.rs"
shot tip-rising-dark --dark --hover 46,63 --tip-ms 90 "$fx/sample.rs"
shot scale-150 --light --scale 1.5 "$fx/sample.rs"
shot small --light --size 520x360 "$fx/sample.rs"
shot files-pane --light --files --folder "$fx" "$fx/sample.rs"
shot tabs --dark "$fx/sample.md" "$fx/sample.rs" "$fx/sample.toml" "$fx/sample.py" \
    "$fx/turkish.txt" "$fx/cjk.txt" "$fx/crlf.txt"
shot typed --light --goto 5:1 --type "edited " "$fx/sample.rs"
shot dialog-unsaved --dark --goto 5:1 --type "edited " --dialog unsaved "$fx/sample.rs"
shot recovered-light --light --goto 5:1 --type "edited " --demo-recovered 2 "$fx/sample.rs"
shot recovered-dark --dark --goto 5:1 --type "edited " --demo-recovered 1 "$fx/sample.rs"
shot update-available --light --update-bar available "$fx/sample.rs"
shot update-installing --dark --update-bar installing "$fx/sample.rs"
# A refusal of the guarded update (`updater::refusal_text`, Busy), as the toast says it.
shot update-busy-light --light --update-bar available --toast "Another copy of mdedit is installing an update. Wait for it to finish, then try again." "$fx/sample.rs"
shot update-busy-dark --dark --update-bar available --toast "Another copy of mdedit is installing an update. Wait for it to finish, then try again." "$fx/sample.rs"
shot update-installed --dark --update-bar installed
shot update-installed-plain --light --update-bar installed-plain

# Menus with their icons, both themes, checked items.
shot menu-main-dark --dark --menu main "$fx/sample.rs"
shot menu-view-checked-dark --dark --wrap --whitespace --minimap --menu view "$fx/sample.rs"
shot menu-view-checked --light --wrap --whitespace --minimap --menu view "$fx/sample.rs"
shot menu-macro-rec --dark --menu macro-rec "$fx/sample.rs"
shot menu-minimap --light --minimap --menu minimap "$fx/sample.rs"
shot menu-find-opts --dark --find ring --match-case --regex --menu find "$fx/sample.rs"
shot menu-find-opts-light --light --find ring --whole-word --menu find "$fx/sample.rs"
shot menu-recent-dark --dark --menu recent "$fx/sample.rs" "$fx/sample.md" "$fx/sample.toml"
shot menu-eol-dark --dark --menu eol "$fx/sample.rs"
shot menu-encoding-light --light --menu encoding "$fx/sample.rs"

# Split view: the second pane's tab marked, a dragged divider (not half), the second pane at the left.
shot split-ratio --dark --split --split-ratio 0.35 --hover 441,300 --goto 12:5 "$fx/sample.rs" "$fx/sample.md"
shot split-left --light --split --split-left --split-ratio 0.62 "$fx/sample.rs" "$fx/sample.md"

# Macros: saved ones in the menu, the dialog that deletes them, the box that asks a name.
shot menu-macro-saved --light --demo-macros --menu macro "$fx/sample.rs"
shot menu-macro-saved-dark --dark --demo-macros --menu macro "$fx/sample.rs"
shot dialog-macros --dark --demo-macros --dialog macros "$fx/sample.rs"
shot dialog-macros-light --light --demo-macros --dialog macros --size 700x400 "$fx/sample.rs"
# Settings, a page at a time (docs/settings-redesign.md on mock/settings): every page in both
# themes at 1280x800, the AI pages with a custom provider and the answers the engine would give
# (--ai-demo), and the tallest pages at the smallest window, 520x360.
custom=(--pref ai_connection=openai --pref ai_preset=custom --pref "ai_custom_0_name=LM Studio (local)" --pref ai_custom_0_url=http://localhost:1234/v1)
for t in "" "-dark"; do
    th=--light
    [ -n "$t" ] && th=--dark
    for page in appearance editor indentation typing notes-library tabs updates; do
        shot "settings-$page$t" $th --dialog settings --settings-section "$page" "$fx/sample.rs"
    done
    shot "settings-ai-service$t" $th "${custom[@]}" --ai-demo settings "$fx/sample.rs"
    shot "settings-ai-stopping$t" $th --ai-demo settings-stopping "$fx/sample.rs"
    shot "settings-ai-shutdown-failed$t" $th --ai-demo settings-shutdown-failed "$fx/sample.rs"
    shot "plan-split-writing$t" $th --plan-demo split-writing "$fx/sample.rs"
    shot "plan-split-checking$t" $th --plan-demo split-checking "$fx/sample.rs"
    shot "settings-ai-rewrite$t" $th --pref ai_connection=claude-api --ai-demo settings --settings-section ai-rewrite "$fx/sample.rs"
    # The task window's page: what opens after a run (D-211) and its limits (D-203).
    shot "settings-ai-tasks$t" $th --pref ai_connection=claude-api --ai-demo settings --settings-section ai-tasks "$fx/sample.rs"
done
# The other states: the tab rules on (the rows under them enabled), the connection off (AI
# rewrite's rows disabled with the reason), Claude Code found, a model list that failed with a
# model typed, and the window backdrop set to Mica (a shot has no window, so the chrome is flat).
shot settings-tabs-on --light --pref skip_brief=1 --dialog settings --settings-section tabs "$fx/sample.rs"
# A text row with the keyboard (Font): the focus look the toolkit draws for it (since toolkit
# #169, an accent border with a 2 px inner glow), in both themes.
shot settings-field-focus --light --dialog settings --settings-focus font "$fx/sample.rs"
shot settings-field-focus-dark --dark --dialog settings --settings-focus font "$fx/sample.rs"
# M-D: the Typing knob 60 ms after changing a drawn switch (not 60 ms after opening the form), and
# the Files tree's chevron turning, each part way in on the shot's clock, in both themes.
shot settings-switch-light --light --dialog settings --settings-section typing --settings-ms 60 "$fx/sample.rs"
shot settings-switch-dark --dark --dialog settings --settings-section typing --settings-ms 60 "$fx/sample.rs"
shot settings-opening-light --light --dialog settings --motion-clock 67 "$fx/sample.rs"
shot settings-opening-dark --dark --dialog settings --motion-clock 67 "$fx/sample.rs"
shot theme-fading-dark --light --theme-flip dark --motion-clock 85 "$fx/sample.rs"
shot theme-fading-light --dark --theme-flip light --motion-clock 85 "$fx/sample.rs"
# Keep the Theme row on System while simulating a desktop theme flip.
shot theme-fading-settings-dark --dialog settings --theme-flip dark --motion-clock 85 "$fx/sample.rs"
shot theme-fading-settings-light --dialog settings --theme-flip light --motion-clock 85 "$fx/sample.rs"
shot tree-chevron-light --light --files "$fx" --tree-ms 60 "$fx/sample.rs"
shot tree-chevron-dark --dark --files "$fx" --tree-ms 60 "$fx/sample.rs"
shot settings-ai-rewrite-off --light --dialog settings --settings-section ai-rewrite "$fx/sample.rs"
shot settings-ai-service-cli --light --pref ai_connection=claude-code --ai-demo settings "$fx/sample.rs"
shot settings-ai-rewrite-error --light "${custom[@]}" --pref ai_custom_0_model=gpt-4.1-mini --ai-demo settings-error --settings-section ai-rewrite "$fx/sample.rs"
shot settings-appearance-mica --dark --pref backdrop=mica --dialog settings "$fx/sample.rs"
shot settings-scale --light --scale 1.5 --dialog settings --settings-section editor "$fx/sample.rs"
for t in "" "-dark"; do
    th=--light
    [ -n "$t" ] && th=--dark
    shot "settings-min-tabs$t" $th --size 520x360 --dialog settings --settings-section tabs "$fx/sample.rs"
    shot "settings-min-ai-service$t" $th --size 520x360 "${custom[@]}" --ai-demo settings "$fx/sample.rs"
done
shot settings-min-editor --light --size 520x360 --dialog settings --settings-section editor "$fx/sample.rs"
shot settings-min-appearance --light --size 520x360 --dialog settings "$fx/sample.rs"
shot settings-min-ai-rewrite-error --light --size 520x360 "${custom[@]}" --pref ai_custom_0_model=gpt-4.1-mini --ai-demo settings-error --settings-section ai-rewrite "$fx/sample.rs"
shot settings-min-scale2 --light --size 520x360 --scale 2 --dialog settings --settings-section tabs "$fx/sample.rs"
# The Animations switch on Appearance (the owner, 2026-11-25): off, and at the narrowest window
# tall enough to show its row and help, in both themes. On is in settings-appearance.
for t in "" "-dark"; do
    th=--light
    [ -n "$t" ] && th=--dark
    shot "settings-animations-off$t" $th --pref animations=0 --dialog settings "$fx/sample.rs"
    shot "settings-min-animations$t" $th --size 520x560 --dialog settings "$fx/sample.rs"
done

# The AI review with a tick per change (docs/ai-library-plan.md 5.5, D-077), over the README of
# fixtures/review-demo.md and its rewrite beside it: all ticked (the change with the long line is the current
# one, a long line wrapped), some not ticked (dimmed, "not taken"), none ticked (Apply says so
# and cannot be pressed), the preview with some not ticked (the AFTER page shows only the ticked
# changes), and a 400-line file with twenty-eight changes, scrolled to the eighteenth, its scrollbar
# showing, and a review whose document was closed (the banner, Copy result only). The long file and
# its rewrite are made once under target/data.
if ! "$list" && [ ! -f "$data/review-long-after.md" ]; then
    "$py" - "$data" <<'EOF'
import sys
d = sys.argv[1]
old = "".join(f"Line {i} of the notes: the quick brown fox jumps over the lazy dog.\n" for i in range(1, 401))
new = "".join(
    (f"Line {i} of the notes: the quick red fox jumps over the lazy dog.\n" if i % 20 == 0 else
     f"Line {i} of the notes: the quick brown fox jumps over the lazy dog.\n")
    for i in range(1, 401) if i % 50 != 7)
open(d + "/review-long.md", "w", encoding="utf-8", newline="\n").write(old)
open(d + "/review-long-after.md", "w", encoding="utf-8", newline="\n").write(new)
EOF
fi
for t in "" "-dark"; do
    th=--light
    [ -n "$t" ] && th=--dark
    shot "review-hunks$t" $th --size 1280x800 --ai-demo review-hunks "$fx/review-demo.md"
    shot "review-partial$t" $th --size 1280x800 --ai-demo review-partial "$fx/review-demo.md"
    shot "review-nothing$t" $th --size 1280x800 --ai-demo review-nothing "$fx/review-demo.md"
    shot "review-long$t" $th --size 1280x800 --ai-demo review-long "$data/review-long.md"
    shot "review-preview-partial$t" $th --size 1280x800 --ai-demo review-preview-partial "$fx/review-demo.md"
    shot "review-closed$t" $th --size 1280x800 --ai-demo review-closed "$fx/review-demo.md"
done
# The AI bar, an InfoBar card, in each severity: a busy service (warning), a refused key (error),
# AI off (information with its action), a change-free rewrite (information alone), an empty answer.
for th in light dark; do
    for name in bar bar-error bar-info bar-info-plain bar-empty; do
        shot "ai-$name-$th" "--$th" --size 1280x800 --ai-demo "$name" "$fx/review-demo.md"
    done
    shot "ai-bar-520-$th" "--$th" --size 520x500 --ai-demo bar-error "$fx/review-demo.md"
    shot "ai-bar-360-$th" "--$th" --size 360x500 --ai-demo bar-error "$fx/review-demo.md"
done
shot review-min --light --size 800x560 --ai-demo review-partial "$fx/review-demo.md"

# The AI task window over files (5.6, phase W): File them, the plan face, the AI off, Rewrite
# them with a picture and other file, the rewrite's review, and what is sent.
for t in "" "-dark"; do
    th=--light
    [ -n "$t" ] && th=--dark
    shot "task-files$t" $th --size 1280x800 --task-demo files
    shot "task-files-plan$t" $th --size 1280x800 --task-demo files-plan
    shot "task-files-copy$t" $th --size 1280x800 --task-demo files-copy
    shot "task-files-copy-520$t" $th --size 520x600 --task-demo files-copy
    shot "task-files-link$t" $th --size 1280x800 --task-demo files-link
    shot "task-files-move$t" $th --size 1280x800 --task-demo files-move
    shot "task-files-move-520$t" $th --size 520x600 --task-demo files-move
    shot "task-add$t" $th --size 1280x800 --task-demo files-add
    shot "task-from$t" $th --size 1280x800 --task-demo files-from
    # A group with a long, deep folder and a section typed: the folder is cut from its left to
    # the room the row leaves it, never over the section field; shorter at 760 px, left out at 520.
    shot "task-dest-long$t" $th --size 1280x800 --task-demo files-long-dest
    shot "task-dest-long-760$t" $th --size 760x700 --task-demo files-long-dest
    shot "task-dest-long-520$t" $th --size 520x600 --task-demo files-long-dest
    shot "task-files-off$t" $th --size 1280x800 --task-demo files-off
    shot "task-other$t" $th --size 1280x800 --task-demo files-other
    shot "task-edit-off$t" $th --size 1280x800 --task-demo files-other-off
    shot "task-edit-off-520$t" $th --size 520x600 --task-demo files-other-off
    shot "task-review$t" $th --size 1280x800 --task-demo review
    # The hand-driven run of 2026-11-25: the card grown in a large window, the plan face with no
    # group (Add off, the reason), Esc's warning in the window, and an empty window.
    shot "task-big$t" $th --size 1920x1080 --task-demo files
    shot "task-plan-nogroup$t" $th --size 1280x800 --task-demo files-plan-nogroup
    shot "task-esc$t" $th --size 1280x800 --task-demo files-esc
    shot "task-empty$t" $th --size 1280x800 --task-demo files-empty
    shot "task-files-520$t" $th --size 520x600 --task-demo files
    # Files of the same bytes (phase 5, item 4): the copy's row says "the same as pasta.md",
    # at both widths; the mark takes the place of "read and sent" in a narrow window.
    shot "task-files-same$t" $th --size 1280x800 --task-demo files-same
    shot "task-files-same-520$t" $th --size 520x600 --task-demo files-same
    # Fable's review of the task fixes: Settings opened from the window, in front of it.
    shot "task-settings$t" $th --size 1280x800 --task-demo files-settings
    # Fable's second review: the Add menu open in a narrow window, over the line under the title.
    shot "task-add-800$t" $th --size 800x700 --task-demo files-add
    # D-248: the line a folder walk stopped at the window's cap says, at both widths.
    shot "task-files-stopped$t" $th --size 1280x800 --task-demo files-stopped
    shot "task-files-stopped-520$t" $th --size 520x600 --task-demo files-stopped
    # D-249/D-250: the question a folder add of more than 200 files asks, at both widths, on a
    # window that has files and on an empty one (the first add).
    shot "task-files-ask$t" $th --size 1280x800 --task-demo files-ask
    shot "task-files-ask-520$t" $th --size 520x600 --task-demo files-ask
    shot "task-files-ask-empty$t" $th --size 1280x800 --task-demo files-ask-empty
    # A folder the walk could not read at all says so in the window (D-250).
    shot "task-files-unreadable$t" $th --size 1280x800 --task-demo files-unreadable
    # A folder that brought nothing new says so (D-251).
    shot "task-files-nothing-new$t" $th --size 1280x800 --task-demo files-nothing-new
    # Stop on Edit each with the next file asked for ahead says it was not written (D-326).
    shot "task-edit-stopped-ahead$t" $th --size 1280x800 --task-demo edit-stopped-ahead
    shot "task-edit-stopped-ahead-520$t" $th --size 520x600 --task-demo edit-stopped-ahead
    # Its run done, a file dropped in during it waits for the next press (review of #54, 1).
    shot "task-edit-added-wait$t" $th --size 1280x800 --task-demo edit-added-wait
    shot "task-edit-added-wait-520$t" $th --size 520x600 --task-demo edit-added-wait
    # The AI changed nothing in a file changed on disk since it was sent: the run stops at it
    # (review of #54, 3).
    shot "task-edit-changed-since-sent$t" $th --size 1280x800 --task-demo edit-changed-since-sent
    shot "task-edit-changed-since-sent-520$t" $th --size 520x600 --task-demo edit-changed-since-sent
    for state in parts parts-pick parts-asking parts-off parts-too-big parts-unreadable parts-none parts-ready \
        parts-one parts-keys parts-stopped parts-switch parts-field-menu files-asking edit-asking \
        parts-keep parts-stale parts-unblocked parts-sent-retry parts-new; do
        shot "task-$state$t" "$th" --size 1280x800 --task-demo "$state"
        shot "task-$state-520$t" "$th" --size 520x600 --task-demo "$state"
    done
    # The prompt history (D-312): the box's button with the list closed, the list open (wide
    # and at 520 px: at 600 px and under its dates go), and the setting off (no button).
    shot "task-history-closed$t" "$th" --size 1280x800 --task-demo parts
    shot "task-history-open$t" "$th" --size 1280x800 --task-demo parts-history-open
    shot "task-history-open-520$t" "$th" --size 520x600 --task-demo parts-history-open
    shot "task-history-off$t" "$th" --size 1280x800 --pref ai_history=off --task-demo parts
    # A full list of ten in a window too short for it: as many lines as fit, "1–n of 10" in its
    # heading, its foot inside the window and nothing over the box.
    shot "task-history-short$t" "$th" --size 1280x480 --task-demo parts-history-full
    shot "task-history-unreadable$t" "$th" --size 1280x800 --task-demo parts-history-unreadable
    shot "task-history-too-large$t" "$th" --size 1280x800 --task-demo parts-history-too-large
    shot "edit-checkpoint-warning$t" "$th" --size 1280x800 --toast '!pasta.md rewritten, but the run record could not be updated: the record is busy' "$fx/sample.rs"
    shot "edit-rewrite-busy$t" "$th" --size 1280x800 --toast '!The run record is busy. Apply again to retry.' "$fx/sample.rs"
    shot "library-move-partial$t" "$th" --size 1280x800 --toast '!The move of “Taxes 2026” from Personal to Work is incomplete (the original listing changed). Check both groups.' "$fx/sample.rs"
    shot "edit-close-checkpoint-warning$t" "$th" --size 1280x800 --toast '!The run record could not be updated: the run record changed before it could be updated.' "$fx/sample.rs"
    shot "undo-recovery-changed$t" "$th" --size 1280x800 --toast '!The recovery marker or run record changed. Open AI runs and review it again.' "$fx/sample.rs"
    shot "parts-review-whitespace-match$t" "$th" --size 1280x800 --task-demo parts-review-whitespace-match
    shot "parts-report-copy-source-changed$t" "$th" --size 1280x800 --task-demo parts-report-copy-source-changed
    shot "ai-base-url-refused$t" "$th" --size 1280x800 --ai-demo bar-url-refused "$fx/sample.rs"
    shot "ai-provider-termination$t" "$th" --size 1280x800 --ai-demo provider-termination "$fx/sample.rs"
    shot "ai-redirect-refused$t" "$th" --size 1280x800 --ai-demo bar-redirect-refused "$fx/sample.rs"
    # Loopback ignores the system proxy. A refusal from the local server is an ordinary connection error.
    shot "settings-ai-loopback-unavailable$t" "$th" "${custom[@]}" --pref ai_custom_0_model=gpt-4.1-mini --ai-demo settings-error --settings-section ai-rewrite "$fx/sample.rs"
    # The examples a task shows while it has no saved prompt (4.6, 1): five, each tagged "an
    # example"; the third under the pointer; one clicked, its text in the box; and the stacked
    # 520 px window, where three fit and the rest scroll.
    shot "task-examples$t" "$th" --size 1280x800 --task-demo parts-examples
    shot "task-examples-hover$t" "$th" --size 1280x800 --task-demo parts-examples --hover 400,268
    shot "task-examples-filled$t" "$th" --size 1280x800 --task-demo parts-examples-filled
    shot "task-examples-520$t" "$th" --size 520x600 --task-demo parts-examples
    # Hover inside each segment of the switch, including its narrow strip. The shot clock
    # advances the real tooltip's rest delay, just as it does for the status strip.
    tip_names=(write file cut edit parts)
    tip_wide=(270 367 462 555 655)
    tip_narrow=(68 131 177 224 286)
    for i in "${!tip_names[@]}"; do
        shot "task-tip-${tip_names[i]}$t" "$th" --size 1280x800 --task-demo parts --hover "${tip_wide[i]},134"
        shot "task-tip-${tip_names[i]}-520$t" "$th" --size 520x600 --task-demo parts --hover "${tip_narrow[i]},102"
    done
    shot "task-tip-off$t" "$th" --size 1280x800 --task-demo parts-off --hover "${tip_wide[3]},134"
    shot "task-tip-off-520$t" "$th" --size 520x600 --task-demo parts-off --hover "${tip_narrow[3]},102"
done
# Write notes (pictures plan, phase V3): the window with a thumbnail and what each picture is
# sent as, its Options, while the pictures are looked at, a failed look, a model that reads no
# pictures, the limit, and the AI off. Then (pictures plan 13) the first window ever saying a
# picture is sent whole, and "What is sent" as a card: the first look's pictures and text, the
# arrange with no picture in it, the AI off. Then the plan card (phase V4): a note per room
# in two sections with the unused picture, and the same as one note with a heading per room.
for t in "" "-dark"; do
    th=--light
    [ -n "$t" ] && th=--dark
    for d in notes notes-options notes-looking notes-failed notes-arrange-failed notes-no-vision notes-limit notes-off notes-first notes-sent notes-sent-arrange notes-sent-off \
        notes-plan notes-plan-one notes-empty notes-failed-all; do
        shot "task-$d$t" $th --size 1280x800 --task-demo "$d"
    done
    # The report of Write them up, offering File its parts from the first note (4.5, 1), wide
    # and at 760 px, where the button gives way to keep the title its room.
    shot "task-notes-report$t" $th --size 1280x800 --task-demo notes-report
    shot "task-notes-report-760$t" $th --size 760x700 --task-demo notes-report
    # Its link clicked after the note was taken out of the library: the toast says why and no
    # window opens (review of #47, 5).
    shot "task-notes-report-gone$t" $th --size 1280x800 --task-demo notes-report \
        --toast "!“the-kitchen.md” is not a note of the library any more."
    # Options in a low window: drawn whole, its lines closer (finding 15).
    shot "task-notes-options-400$t" $th --size 900x400 --task-demo notes-options
done
shot task-sent --light --size 1280x800 --task-demo sent
shot pref-tab8 --light --pref tab_width=8 "$fx/tabs-controls.txt"
shot pref-no-numbers --light --pref line_numbers=0 --pref highlight_line=0 --goto 12:5 "$fx/sample.rs"
shot pref-font18 --light --pref font_size=18 "$fx/sample.rs"
shot pref-family --light --pref "font_family=DejaVu Sans Mono" "$fx/sample.rs"
shot pref-family-unknown --light --pref "font_family=No Such Font 123" "$fx/sample.rs"
shot macro-name-prompt --light --demo-macros --macro-prompt "Bullet the line" "$fx/sample.rs"

# Fold chevrons: the pointer in the gutter (faint chevrons, one hovered), a folded block, both themes.
shot fold-gutter --light --hover 46,263 "$fx/sample.rs"
shot fold-gutter-dark --dark --hover 46,263 --fold 27 "$fx/sample.rs"
shot fold-gutter-wrap --light --wrap --size 700x500 --hover 46,264 "$fx/sample.md"
shot fold-box-hover --light --fold 10 --hover 230,263 "$fx/sample.rs"

# A menu taller than its window: kept below the title row, scrolling, and scrolled to its end.
shot menu-tall-main --light --size 1000x520 --menu main "$fx/sample.rs"
shot menu-tall-main-end --light --size 1000x520 --menu main-end "$fx/sample.rs"

# The command palette: empty (open tabs), commands, go to line, symbols, both themes.
shot palette-empty --light --palette "" "$fx/sample.rs" "$fx/sample.md"
shot palette-empty-dark --dark --palette "" "$fx/sample.rs" "$fx/sample.md"
shot palette-commands --light --palette ">fold" "$fx/sample.rs"
shot palette-commands-dark --dark --palette ">fold" "$fx/sample.rs"
shot palette-line --light --palette ":120" "$fx/sample.rs"
shot palette-line-dark --dark --palette ":120" "$fx/sample.rs"
shot palette-symbols --light --palette "@" "$fx/sample.rs"
shot palette-symbols-dark --dark --palette "@" "$fx/sample.rs"
# The query box's edit menu (Shift+F10), over the card and past it.
shot palette-field-menu --light --palette ">fold" --field-menu "$fx/sample.rs"
shot palette-field-menu-dark --dark --palette ">fold" --field-menu "$fx/sample.rs"

# Compare two files: the two versions of compare-*.rs, scrolled to a change, with the minimap, and
# a file against its saved text.
shot compare --light --compare "$fx/compare-a.rs" "$fx/compare-b.rs"
shot compare-dark --dark --compare "$fx/compare-a.rs" "$fx/compare-b.rs"
shot compare-scrolled --light --minimap --next-difference 5 --compare "$fx/compare-a.rs" "$fx/compare-b.rs"
shot compare-scrolled-dark --dark --minimap --next-difference 4 --compare "$fx/compare-a.rs" "$fx/compare-b.rs"
shot compare-saved --dark --minimap --type "// edited " --compare-saved "$fx/compare-a.rs"
shot compare-saved-light --light --type "// edited " --compare-saved "$fx/compare-a.rs"
shot menu-view-compare --light --menu view "$fx/sample.rs" "$fx/sample.md"
# Copy a change across: the caret in the first difference, then its lines go to the other side (or
# come from it) and the comparison is made again; the View menu with the caret in a difference.
shot compare-copied --light --next-difference 1 --copy-change across --compare "$fx/compare-a.rs" "$fx/compare-b.rs"
shot compare-taken-dark --dark --next-difference 1 --copy-change take --compare "$fx/compare-a.rs" "$fx/compare-b.rs"
shot menu-view-compared --light --menu view --next-difference 1 --compare "$fx/compare-a.rs" "$fx/compare-b.rs"
shot menu-view-compared-dark --dark --menu view --next-difference 1 --compare "$fx/compare-a.rs" "$fx/compare-b.rs"

# Replace in files, in a folder made fresh for each shot (the report shot really replaces).
rfolder() {
    if "$list"; then return; fi
    rm -rf "$data/rfolder"
    mkdir -p "$data/rfolder/sub"
    cp "$fx/sample.rs" "$fx/sample.py" "$fx/sample.md" "$data/rfolder/"
    cp "$fx/sample.rs" "$data/rfolder/sub/ring.rs"
}
rfolder
shot replace-files-panel --light --folder "$data/rfolder" --find self --find-in-files --results-replace this "$data/rfolder/sample.rs"
rfolder
shot replace-files-dialog --light --folder "$data/rfolder" --find self --find-in-files --results-replace this --replace-dialog "$data/rfolder/sample.rs"
rfolder
shot replace-files-dialog-dark --dark --folder "$data/rfolder" --find self --find-in-files --results-replace this --replace-dialog "$data/rfolder/sample.rs"
rfolder
shot replace-files-report --light --folder "$data/rfolder" --find self --find-in-files --results-replace this --replace-report "$data/rfolder/sample.rs"
rfolder
shot replace-files-report-dark --dark --folder "$data/rfolder" --find self --find-in-files --results-replace this --replace-report "$data/rfolder/sample.rs"
if ! "$list"; then rm -rf "$data/rfolder"; fi

# One file in both panes: each pane its own caret, selection, scroll, folds and minimap.
shot same-file-split --light --minimap --split-same --select 9:1-14:3 --other-fold 16 --other-goto 70:1 "$fx/sample.rs"
shot same-file-split-dark --dark --minimap --split-same --goto 3:1 --other-goto 40:1 --other-scroll 120 "$fx/sample.rs"
shot same-file-split-left --light --split-same --split-left --split-ratio 0.55 --wrap --size 900x600 --other-goto 60:1 "$fx/sample.md"
shot same-file-split-find --dark --minimap --split-same --find self --other-goto 60:1 "$fx/sample.rs"

# Preview in mdview: the View menu no longer lists the preview (issue #7), the tab menu of a
# Markdown file says what a click does (a file of another language lists the preview only while it
# is previewed), and the mark of a previewed document.
shot menu-view-md --light --menu view "$fx/sample.md"
shot menu-view-md-linked-dark --dark --demo-link --menu view "$fx/sample.md"
shot menu-view-rs-linked --light --demo-link --menu view "$fx/sample.rs"
shot menu-tab-md --light --menu tab "$fx/sample.md" "$fx/sample.rs"
shot menu-tab-md-linked-dark --dark --demo-link --menu tab "$fx/sample.md" "$fx/sample.rs"
if ! "$list"; then
"$py" - "$data/preview-scroll.md" <<'EOF'
import sys
from pathlib import Path
Path(sys.argv[1]).write_text("# Preview scroll\n\n" + "".join(
    f"Paragraph {i}. The preview and the editor scroll together.\n\n" for i in range(1, 81)
), encoding="utf-8")
EOF
fi
shot preview-scrollbar-light --light --preview-pane --goto 45:1 "$data/preview-scroll.md"
shot preview-scrollbar-dark --dark --preview-pane --goto 45:1 "$data/preview-scroll.md"
shot preview-switch-waiting-light --light --preview-pane --preview-switch "$fx/sample.md" "$data/preview-scroll.md"
shot preview-switch-waiting-dark --dark --preview-pane --preview-switch "$fx/sample.md" "$data/preview-scroll.md"
# Pictures in lists (D-344): a 1600 x 900 screenshot under a bullet drawn at most 400 px wide in
# the preview, and the same picture opened whole by a click on it.
if ! "$list"; then
"$py" - "$data/list-picture.png" <<'EOF'
import struct
import sys
import zlib

W, H = 1600, 900


def row(y):
    out = bytearray(b"\x00")
    if y < 64:
        return out + bytes((38, 70, 140)) * W
    if y >= H - 40:
        return out + bytes((225, 230, 238)) * W
    body = (255, 255, 255) if (y - 64) // 48 % 2 == 0 else (244, 247, 251)
    if 110 <= y < 150:
        body = (60, 120, 200)
    return out + bytes((232, 238, 246)) * 360 + bytes(body) * (W - 400) + bytes((210, 216, 226)) * 40


def chunk(kind, data):
    crc = struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
    return struct.pack(">I", len(data)) + kind + data + crc


raw = b"".join(bytes(row(y)) for y in range(H))
png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", W, H, 8, 2, 0, 0, 0))
png += chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")
open(sys.argv[1], "wb").write(png)
EOF
printf '%s\n' "# Release checklist" "" "- Build the installer and check its size." "" \
    "  ![The installer's first screen](list-picture.png)" "" "- Sign the files." "- Upload them." \
    > "$data/list-picture.md"
fi
shot preview-list-picture-light --light --preview-pane "$data/list-picture.md"
shot preview-list-picture-dark --dark --preview-pane "$data/list-picture.md"
shot preview-picture-open-light --light --preview-pane --preview-click 900,370 "$data/list-picture.md"
shot preview-picture-open-dark --dark --preview-pane --preview-click 900,370 "$data/list-picture.md"
shot previewing --light --demo-link --goto 12:3 "$fx/sample.md"
shot previewing-dark --dark --demo-link --goto 12:3 "$fx/sample.md"
# A document that has no file is previewed too: the commands are listed for it, and it carries
# the mark while mdview shows its text.
shot menu-view-untitled --light --new --menu view
shot menu-tab-untitled-linked-dark --dark --new --demo-link --menu tab "$fx/sample.md"
shot previewing-untitled --light --new --demo-link --type $'# Draft\n\nNot saved yet.\n'
shot previewing-untitled-dark --dark --new --demo-link --type $'# Draft\n\nNot saved yet.\n'

# Issues #7 and #8. The Preview button's arrow: the three modes to open once, then the button's
# own as a radio (drawn as with mdview found); mdview chosen for the button. The bar with New,
# Save (lit by an edit) and AI edit while the AI is on, the AI menu under AI edit, and the bar at
# 900 and 560 px. The settings rows: the preview mode on Editor, the rich paste on Typing, both at
# 520x360 too.
for t in "" "-dark"; do
    th=--light
    [ -n "$t" ] && th=--dark
    shot "preview-menu$t" $th --menu preview "$fx/sample.md"
    shot "preview-menu-mdview$t" $th --pref preview_mode=mdview --menu preview "$fx/sample.md"
    shot "bar-new-save-ai$t" $th --pref ai_connection=claude-api --type x "$fx/sample.md"
    shot "bar-ai-menu$t" $th --pref ai_connection=claude-api --menu bar-ai "$fx/sample.md"
    # A saved-prompt row early in its hover fade, with the Modify buttons showing.
    shot "bar-ai-prompt-hover$t" $th --pref ai_connection=claude-api --menu bar-ai-prompts --motion-clock 17 "$fx/sample.md"
    shot "bar-ai-prompt-hover-150$t" $th --scale 1.5 --pref ai_connection=claude-api --menu bar-ai-prompts --motion-clock 17 "$fx/sample.md"
    # A document with no preview: AI edit takes the Preview button's place beside Notes.
    shot "bar-ai-no-preview$t" $th --pref ai_connection=claude-api "$fx/sample.rs"
    shot "bar-900$t" $th --size 900x500 --pref ai_connection=claude-api --type x "$fx/sample.md"
    shot "bar-560$t" $th --size 560x500 --pref ai_connection=claude-api --type x "$fx/sample.md"
    shot "settings-editor-preview$t" $th --dialog settings --settings-section editor "$fx/sample.md"
    shot "settings-typing-rich$t" $th --pref paste_rich=true --dialog settings --settings-section typing "$fx/sample.md"
    shot "settings-min-typing$t" $th --size 520x360 --dialog settings --settings-section typing "$fx/sample.md"
    # The Preview button lit while its own mode's preview is on: in mdview, and side by side;
    # the arrow then offers to stop it. The empty screen's hint in the smallest text area.
    shot "preview-lit-mdview$t" $th --pref preview_mode=mdview --demo-link "$fx/sample.md"
    shot "preview-lit-side$t" $th --pref preview_mode=side-by-side --demo-link "$fx/sample.md"
    shot "preview-menu-open-mdview$t" $th --pref preview_mode=mdview --demo-link --menu preview "$fx/sample.md"
    shot "preview-menu-open-side$t" $th --pref preview_mode=side-by-side --demo-link --menu preview "$fx/sample.md"
    shot "empty-min-files$t" $th --size 520x400 --files
done
shot settings-min-editor-dark --dark --size 520x360 --dialog settings --settings-section editor "$fx/sample.rs"

# Emoji presentation: the first line is colour clusters, the second the bare characters (text
# glyphs); the caret after the keycap on line 3 must sit right after it.
shot emoji --light "$fx/emoji.txt"
shot emoji-dark --dark "$fx/emoji.txt"
shot emoji-caret --light --goto 3:11 "$fx/emoji.txt"

# Indentation follows the file: the field in the status strip, its tooltip, and where the strip is
# too crowded for it (the tooltip then sits on the language field).
shot status-indent-tip --light --size 720x400 --hover 555,387 "$fx/sample.rs"
shot status-indent-crowded --light --size 520x400 --zoom 150 --demo-link --select 1:1-30:1 --hover 340,387 "$fx/sample.md"

# A changed document over 64 MiB gets no crash copy: the strip's left side says so (tooltip on hover).
shot recovery-too-big --light --size 720x400 --type "x" --hover 60,387 "$data/100mb.txt"
shot recovery-too-big-dark --dark --size 720x400 --type "x" --hover 60,387 "$data/100mb.txt"
# Narrow, with crowded right-hand fields beside the notice: the right fields crowd it (zoom, Previewing).
shot recovery-too-big-520 --light --size 520x400 --zoom 150 --demo-link --type "x" --hover 60,387 "$data/100mb.txt"
shot recovery-too-big-520-dark --dark --size 520x400 --zoom 150 --demo-link --type "x" --hover 60,387 "$data/100mb.txt"

# Word completion and snippets: the list under the caret (words of the file, then a Markdown
# snippet beside its words), the first snippet taken with its stop selected, the list above the caret
# when there is no room below, and the setting.
shot complete-words --light --goto 8:4 --menu complete "$fx/complete.md"
shot complete-words-dark --dark --goto 8:4 --menu complete "$fx/complete.md"
shot complete-snippet --light --goto 10:4 --menu complete "$fx/complete.md"
shot complete-snippet-dark --dark --goto 10:4 --menu complete "$fx/complete.md"
shot complete-snippet-taken --light --goto 10:4 --menu complete-snippet "$fx/complete.md"
shot complete-snippet-taken-dark --dark --goto 10:4 --menu complete-snippet "$fx/complete.md"
shot complete-above --light --size 900x340 --goto 8:4 --menu complete "$fx/complete.md"

# The window as the client-drawn margin shows it (--frame): the shadow and the rounded corners over
# a flat backdrop, at scale 1 and 2 in both themes, and the other two choices of Window corners.
# The Settings dialog's Appearance page has the row.
shot frame-round-light --light --size 520x300 --frame round "$fx/sample.rs"
shot frame-round-dark --dark --size 520x300 --frame round "$fx/sample.rs"
shot frame-round-light-2x --light --size 520x300 --scale 2 --frame round "$fx/sample.rs"
shot frame-round-dark-2x --dark --size 520x300 --scale 2 --frame round "$fx/sample.rs"
shot frame-small-light --light --size 520x300 --frame small "$fx/sample.rs"
shot frame-square-light --light --size 520x300 --frame square "$fx/sample.rs"

# The plan screen (docs/ai-library-plan.md 5.3), from documents built in the program, in both
# themes: headings with every line in a note, calm gaps, the rest ticked and selected, a warning and
# a moved boundary, the same file split before, the name field open, 160 notes (the density strip),
# and 800x600 (no preview).
for t in "" "-dark"; do
    th=--light
    [ -n "$t" ] && th=--dark
    shot "plan-split$t" $th --plan-demo split
    shot "plan-split-gaps$t" $th --plan-demo split-gaps
    shot "plan-split-rest$t" $th --plan-demo split-rest
    shot "plan-split-warn$t" $th --plan-demo split-warn
    shot "plan-split-again$t" $th --plan-demo split-again
    shot "plan-split-relink$t" $th --plan-demo split-relink
    shot "plan-split-group-limit$t" $th --plan-demo split-group-limit
    shot "plan-split-rename$t" $th --plan-demo split-rename
    shot "plan-split-rename-menu$t" $th --plan-demo split-rename --field-menu
    shot "plan-split-many$t" $th --plan-demo split-many
    shot "plan-split-small$t" $th --size 800x600 --plan-demo split-small
done

# The original in the Recycle Bin (5.4): the box offered, ticked with its sentence and the footer's,
# wanted while lines are in no note (the strip's gaps in the warning colour, and the one-click
# answer), and each reason the window can draw: a drive with no bin, a run of more than one
# document, a bin the system does not offer. Then the report of a split that put its original in
# the bin, still listed in a group, and of one whose original stayed, with the reason.
for t in "" "-dark"; do
    th=--light
    [ -n "$t" ] && th=--dark
    shot "plan-split-bin-offered$t" $th --plan-demo split-bin-offered
    shot "plan-split-bin$t" $th --plan-demo split-bin
    shot "plan-split-bin-gaps$t" $th --plan-demo split-bin-gaps
    shot "plan-split-bin-wanted$t" $th --plan-demo split-bin-wanted
    shot "plan-split-bin-drive$t" $th --plan-demo split-bin-drive
    shot "plan-split-bin-several$t" $th --plan-demo split-bin-several
    shot "plan-split-bin-system$t" $th --plan-demo split-bin-system
    shot "plan-split-bin-report$t" $th --plan-demo split-bin-report
    shot "plan-split-bin-kept$t" $th --plan-demo split-bin-kept
    shot "plan-split-verification-report$t" $th --plan-demo split-verification-report
    shot "plan-split-open-skipped$t" $th --plan-demo split-open-skipped
done

# Split by AI (5.2), with a connection chosen and a made-up answer (no request is made): the panel
# with split prompts, the line while it asks, a plan from the AI with a boundary moved to a
# paragraph's edge and an overlap, 240 notes of which 54 are dropped, an answer that could not be
# read, and a document too long to send.
ai="--pref ai_connection=claude-api --pref ai_model_claude-api=claude-opus-5-5 --pref ai_effort_claude-api=high"
for t in "" "-dark"; do
    th=--light
    [ -n "$t" ] && th=--dark
    shot "plan-split-ai-ask$t" $th $ai --plan-demo split-ai-ask
    shot "plan-split-ai-asking$t" $th $ai --plan-demo split-ai-asking
    shot "plan-split-ai$t" $th $ai --plan-demo split-ai
    shot "plan-split-ai-dropped$t" $th $ai --plan-demo split-ai-dropped
    shot "plan-split-ai-unreadable$t" $th $ai --plan-demo split-ai-unreadable
    shot "plan-split-ai-long$t" $th $ai --plan-demo split-ai-long
done

# "AI runs…" (5.9): the list, the question before undoing a run, and the question when the run's
# source is in the Recycle Bin (that one is never a question: it says what to put back).
for t in "" "-dark"; do
    th=--light
    [ -n "$t" ] && th=--dark
    shot "runs$t" $th --dialog runs
    shot "runs-finishing$t" $th --dialog runs --toast "Finishing the run…"
    shot "runs-checking-undo$t" $th --dialog runs --toast "Checking what Undo can remove…"
    shot "runs-undoing$t" $th --dialog run-undo --toast "Undoing the run…"
    shot "runs-undo-group$t" $th --dialog run-undo-group
    shot "history-exit-pending$t" $th --toast "~Finishing saved instruction changes before exit…"
    shot "history-exit-stalled$t" $th --toast "~Saved instructions are still waiting. Close again to exit without saving the session, or keep waiting."
    shot "result-changed-on-open$t" $th --toast "~That file changed since the search. The match was not selected." "$fx/sample.rs"
    shot "task-files-drop-during-write$t" $th --task-demo files-drop-during-write --toast "!Files dropped while writing were left out. Add them after the write."
    shot "import-adding$t" $th --toast "~Adding the folder's files…"
    shot "history-exit-locked$t" $th --toast "!The saved instruction file is locked by another window. Retry the change, or close again to exit."
    shot "task-files-adding$t" $th --task-demo files-adding
    # The write is underway, so Cancel and Make the plan are disabled.
    shot "parts-filing$t" $th --task-demo parts-filing
    shot "runs-undo$t" $th --dialog run-undo
    shot "runs-undo-recycled$t" $th --dialog run-undo-recycled
    # Undo refuses when the original the notes were cut from is gone or has changed, and a record
    # of a later version is listed with nothing to press.
    shot "runs-undo-original$t" $th --dialog run-undo-original
    # A run that died before its notes: the two a later run of the same plan wrote stay.
    shot "runs-undo-later$t" $th --dialog run-undo-later
    shot "runs-undone-later$t" $th --dialog run-undone-later
    # Undo of "Move them in": the question names each file it puts back; the report says what
    # went back, and what was kept and why.
    shot "runs-undo-moved$t" $th --dialog run-undo-moved
    shot "runs-undone-moved$t" $th --dialog run-undone-moved
    # Undo of Write notes (phase V5): its notes and the copies of its pictures go, with their
    # lines; the question says how many of each.
    shot "runs-undo-pictures$t" $th --dialog run-undo-pictures
    # Its report when a note changed since is kept: the copy that note shows stays with it.
    shot "runs-undone-pictures$t" $th --dialog run-undone-pictures
    shot "runs-newer$t" $th --dialog runs-newer
    # A run whose signature is not this account's, an unsigned one that reaches outside the
    # library, and an unsigned one inside it: marked on the row before Undo is pressed.
    shot "runs-standing$t" $th --dialog runs-standing
done

# The question before a library file is deleted: it says the notes it lists are kept on disk.
shot library-delete --light --dialog library-delete "$fx/sample.rs"
shot library-delete-dark --dark --dialog library-delete "$fx/sample.rs"
# The same question with a long group and file name: four lines, and a card grown to hold them.
shot library-delete-long --light --dialog library-delete-long "$fx/sample.rs"
shot library-delete-long-dark --dark --dialog library-delete-long "$fx/sample.rs"
# The question before a section is taken out, with a long section name: its card grows as the
# delete question's does (audit 4, F19).
shot library-remove-long --light --dialog library-remove-long "$fx/sample.rs"
shot library-remove-long-dark --dark --dialog library-remove-long "$fx/sample.rs"

# The "Plan ready" row at the foot of the Notes pane (5.3): a plan Escape kept, with Show and Drop.
for t in "" "-dark"; do
    th=--light
    [ -n "$t" ] && th=--dark
    shot "plan-ready$t" $th --plan-demo split --plan-parked
done

# "Add a folder to the library…" (5.7, phase 4a), from a plan made in the program: the folder's
# files under their subfolders' headings with a preview of the selected file, two sections
# unticked, the library already holding three of them, the same card at 800x600, and a folder over
# the library's 2,000 with the button disabled and the count.
for t in "" "-dark"; do
    th=--light
    [ -n "$t" ] && th=--dark
    shot "import-folder$t" $th --plan-demo folder
    shot "import-folder-sections$t" $th --plan-demo folder-sections
    shot "import-folder-taken$t" $th --plan-demo folder-taken
    shot "import-folder-small$t" $th --size 800x600 --plan-demo folder-small
    shot "import-folder-over$t" $th --plan-demo folder-over
    # Audit 4: two files whose names a library file cannot hold and the library's own folder,
    # left out and said in the header (C5, C6); the library's group of that name keeping its
    # notes in another folder, which the card names and refuses (C4); a folder read until the
    # walk's bound, refused (C8); and an Add refused at the write, said in the footer with the
    # button still on.
    shot "import-folder-skipped$t" $th --plan-demo folder-skipped
    shot "import-folder-elsewhere$t" $th --plan-demo folder-elsewhere
    shot "import-folder-stopped$t" $th --plan-demo folder-stopped
    shot "import-folder-refused$t" $th --plan-demo folder-refused
    # The AI step of 5.7: the scheme, the sorted plan, a batch out, the connection off, an
    # unreadable answer, and the files the AI could not place.
    shot "import-folder-scheme$t" $th --plan-demo folder-scheme
    shot "import-folder-scheme-rename$t" $th --plan-demo folder-scheme-rename
    shot "import-folder-ai$t" $th --plan-demo folder-ai
    shot "import-folder-unsorted$t" $th --plan-demo folder-unsorted
    shot "import-folder-ai-sorting$t" $th --plan-demo folder-ai-sorting
    shot "import-folder-ai-asking$t" $th --plan-demo folder-ai-asking
    shot "import-folder-ai-off$t" $th --plan-demo folder-ai-off
    shot "import-folder-ai-failed$t" $th --plan-demo folder-ai-failed
    # D-311: Settings opened over the card (its "Settings" link, with the AI off) is in front of
    # it, the card hidden until Settings closes, and the library folder held while the card's
    # plan is open.
    shot "import-folder-settings$t" $th --plan-demo folder-ai-off --dialog settings \
        --settings-section notes-library
    # The same over File its parts' review: the review hidden, the folder held.
    shot "settings-library-held$t" $th --size 1280x800 --task-demo parts-review \
        --dialog settings --settings-section notes-library
    # Edit… for the saved prompts held while its tab would open under a plan screen.
    shot "settings-prompts-held$t" $th --size 1280x800 --pref ai_connection=claude-api \
        --plan-demo split --dialog settings --settings-section ai-rewrite
done

# "Move the notes…" (5.12), from a plan made in the program: the card with ready rows (notes that
# carry pictures and rewrite links, D-091), a taken name, a picture whose name is taken, a note
# listed twice, a link and a note outside the library; the same card at 800x600; and the results
# panel after a move, with the files that went with their notes and the links rewritten.
for t in "" "-dark"; do
    th=--light
    [ -n "$t" ] && th=--dark
    shot "move-notes$t" $th --move-demo move
    shot "move-picture-size-limit$t" $th --move-demo picture-size-limit
    shot "move-picture-size-report$t" $th --move-demo picture-size-report
    shot "move-checking$t" $th --move-demo checking
    shot "move-writing$t" $th --move-demo moving
    shot "move-ownership-changed$t" $th --move-demo ownership-changed
    shot "move-listing-changed$t" $th --move-demo listing-changed
    shot "move-notes-small$t" $th --size 800x600 --move-demo move
    shot "move-results$t" $th --move-demo results
    shot "move-picture-check-limit$t" $th --move-demo picture-check-limit
    shot "move-apply-check-limit$t" $th --move-demo apply-check-limit
    shot "move-library-busy$t" $th --move-demo library-busy
    shot "move-library-busy-narrow$t" $th --size 520x600 --move-demo library-busy
    shot "move-legacy-review-kept$t" $th --move-demo legacy-review-kept
    shot "move-legacy-review-edits$t" $th --move-demo legacy-review-edits
    shot "move-legacy-return-folder$t" $th --move-demo legacy-return-folder
done

# "A Markdown note from a file." (5.8): what is sent, the request out, the answer's changes, the
# note as it will be written, and the card with the reason it cannot be made (AI off).
for t in "" "-dark"; do
    th=--light
    [ -n "$t" ] && th=--dark
    shot "note-ready$t" $th $ai --note-demo ready
    shot "note-asking$t" $th $ai --note-demo asking
    shot "note-changes$t" $th $ai --note-demo changes
    shot "note-result$t" $th $ai --note-demo result
    shot "note-blocked$t" $th --note-demo blocked
    # Audit 4, C3: a write that made no note keeps the answer, says why in the footer and
    # leaves the button on.
    shot "note-failed$t" $th $ai --note-demo failed
done
# The card at 800x600, where the preview of the plan card would be dropped.
shot "note-changes-small" --light $ai --size 800x600 --note-demo changes
# Dragging a note in the notes pane (D-130): the note held, its chip at the pointer, and the
# heading it would go into marked, in both themes.
for t in "" "-dark"; do
    th=--light
    [ -n "$t" ] && th=--dark
    shot "library-drag$t" $th --library-demo drag
    shot "library-ai-menu$t" $th --library-demo ai-menu
    # A group's menu, its "Delete this library file…" a danger row (the section's "Remove this
    # section…" is in library-ai-menu).
    shot "library-group-menu$t" $th --library-demo group-menu
    # The text menu opened by the Menu key: under the caret's line, its access keys underlined.
    shot "menu-text-key$t" $th --goto 12:9 --menu text-key "$fx/sample.rs"
done
# The library's sorts (phase 3, items 2 to 4), over a small library the demonstration writes in
# the temporary folder: the sort menu open; the pane in each sort, each note's age at its right
# (D-307); a note and a group held between two rows in the manual sort; and the notes list
# searched for "t", each hint naming its group; the notes head at the narrowest pane, its two
# buttons beside the icon switches (review of #53, F26).
for t in "" "-dark"; do
    th=--light
    [ -n "$t" ] && th=--dark
    for kind in sort-menu sort-name sort-changed sort-opened sort-created sort-manual \
        manual-drag group-drag search head-160; do
        shot "library-$kind$t" $th --library-demo "$kind"
    done
done

for theme in light dark; do
    shot "library-delete-scan-refused-$theme" "--$theme" --library-demo delete-scan-refused "$fx/sample.rs"
    shot "library-delete-replaced-$theme" "--$theme" --library-demo delete-replaced "$fx/sample.rs"
    shot "library-delete-recovered-$theme" "--$theme" --library-demo delete-recovered "$fx/sample.rs"
    shot "library-delete-listing-changed-$theme" "--$theme" --library-demo delete-listing-changed "$fx/sample.rs"
    shot "library-group-limit-$theme" "--$theme" --library-demo group-limit "$fx/sample.rs"
done
shot library-open-log-refused-light --light --library-demo open-log-refused
shot library-open-log-refused-dark --dark --library-demo open-log-refused
shot library-open-log-refused-picture-light --light --preview-pane --preview-click 900,370 --library-demo open-log-refused "$data/list-picture.md"
shot library-open-log-refused-picture-dark --dark --preview-pane --preview-click 900,370 --library-demo open-log-refused "$data/list-picture.md"
shot library-move-target-refused-light --light --library-demo move-target-refused
shot library-move-target-refused-dark --dark --library-demo move-target-refused
shot library-add-group-too-large-light --light --library-demo add-group-too-large
shot library-add-group-too-large-dark --dark --library-demo add-group-too-large
shot library-add-link-too-large-light --light --library-demo add-link-too-large
shot library-add-link-too-large-dark --dark --library-demo add-link-too-large
shot library-note-group-too-large-light --light --library-demo note-group-too-large
shot library-note-group-too-large-dark --dark --library-demo note-group-too-large
shot parts-undo-bin-changed-new-light --light --task-demo parts-undo-bin-changed-new
shot parts-undo-bin-changed-new-dark --dark --task-demo parts-undo-bin-changed-new
shot runs-undo-many-permanent-light --light --dialog runs-undo-many-permanent
shot runs-undo-many-permanent-dark --dark --dialog runs-undo-many-permanent
shot parts-undo-recovery-new-light --light --task-demo parts-undo-recovery-new
shot parts-undo-recovery-new-dark --dark --task-demo parts-undo-recovery-new
shot parts-undo-unverified-new-light --light --task-demo parts-undo-unverified-new
shot parts-undo-unverified-new-dark --dark --task-demo parts-undo-unverified-new

if ! "$list"; then ls "$out" | wc -l; fi
