#!/usr/bin/env bash
# Theme coverage: all six colour families (dark + light) are accepted by the
# installer, the switcher CLI and the embedded Konsole schemes.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
export PATH="$ROOT/tests/fakebin:/usr/bin:/bin"

newhome themes-list
out="$("$BIN" list 2>&1)"; rc=$?
ck "theme list succeeds" '[[ $rc -eq 0 ]] && [[ "$out" == *"Darky themes"* ]]'
for t in blue orange purple green teal rose blue-light orange-light purple-light green-light teal-light rose-light; do
    ck "theme list includes $t" '[[ "$out" == *"$t"* ]]'
done

newhome themes-retheme-teal
mkdir -p "$HOME/.config/ghostty"
out="$(XDG_CURRENT_DESKTOP=KDE "$BIN" --retheme --theme teal 2>&1)"; rc=$?
ck "retheme teal succeeds" '[[ $rc -eq 0 && "$out" == *"Theme switched to Darky Teal."* ]]'
ck "teal ghostty colours" 'grep -q "^background = #060D0C$" "$HOME/.config/ghostty/darky.conf" && grep -q "^foreground = #EFFAF8$" "$HOME/.config/ghostty/darky.conf"'
ck "teal konsole scheme installed" '[ -f "$HOME/.local/share/konsole/DarkyTeal.colorscheme" ] && grep -q "^ColorScheme=DarkyTeal$" "$HOME/.local/share/konsole/Darky.profile"'
ck "embedded schemes include rose/teal variants" '[ -f "$HOME/.local/share/konsole/DarkyRose.colorscheme" ] && [ -f "$HOME/.local/share/konsole/DarkyRoseLight.colorscheme" ] && [ -f "$HOME/.local/share/konsole/DarkyTealLight.colorscheme" ]'

newhome themes-cli-rose-light
out="$(XDG_CURRENT_DESKTOP=KDE "$BIN" theme rose-light 2>&1)"; rc=$?
ck "darky-theme switches to rose-light" '[[ $rc -eq 0 && "$out" == *"Theme switched to Darky Rose Light."* ]]'
ck "rose-light recorded as current" '[ -f "$HOME/.config/darky-backup/current-theme" ] && grep -qx rose-light "$HOME/.config/darky-backup/current-theme"'
ck "rose-light ghostty colours" 'grep -q "^background = #FDF3F8$" "$HOME/.config/ghostty/darky.conf" && grep -q "^foreground = #2A1621$" "$HOME/.config/ghostty/darky.conf"'

ck "unknown theme is still rejected" '! "$BIN" --retheme --theme neon >/dev/null 2>&1'

newhome themes-cli-help
"$BIN" __test install-cli bash >/dev/null 2>&1
ck "darky-theme help lists teal and rose" '"$HOME/.local/bin/darky-theme" --help | grep -q "teal, rose"'

# Interactive installs always show the colour picker, even when --theme was
# passed: the flag becomes the default, Enter keeps it, typing another choice
# switches to that family.
interactive_theme() {
    local answer="$1"; shift
    python3 - "$BIN" "$answer" "$@" <<'PY'
import os, pty, select, sys, time
binary, answer = sys.argv[1], sys.argv[2]
args = sys.argv[3:]
pid, fd = pty.fork()
if pid == 0:
    os.execv(binary, [binary, "__test", "choose-theme", *args])
data = b""
sent = False
deadline = time.time() + 10
status = None
while time.time() < deadline:
    r, _, _ = select.select([fd], [], [], 0.2)
    if r:
        try:
            chunk = os.read(fd, 4096)
        except OSError:
            break
        if not chunk:
            break
        data += chunk
        if not sent and b"Pick a theme" in data:
            os.write(fd, answer.encode() + b"\n")
            sent = True
    else:
        try:
            wpid, st = os.waitpid(pid, os.WNOHANG)
        except ChildProcessError:
            break
        if wpid:
            status = st
            break
sys.stdout.write(data.decode(errors="replace"))
if status is None:
    try:
        _, status = os.waitpid(pid, 0)
    except ChildProcessError:
        status = 0
sys.exit(os.waitstatus_to_exitcode(status) if status is not None else 1)
PY
}

out="$(interactive_theme 4 --theme purple 2>&1)"; rc=$?
ck "interactive picker shows --theme as default" '[[ $rc -eq 0 && "$out" == *"Enter = purple"* ]]'
ck "interactive picker lets user choose another colour" '[[ $rc -eq 0 && "$out" == *"THEME=green"* && "$out" == *"Theme selected: Darky Green"* ]]'
out="$(interactive_theme '' --theme purple 2>&1)"; rc=$?
ck "interactive picker Enter keeps --theme default" '[[ $rc -eq 0 && "$out" == *"THEME=purple"* ]]'

# The Fastfetch startup banner is opt-in in the legacy CLI.
newhome themes-banner-cli
"$BIN" __test install-cli bash >/dev/null 2>&1
mkdir -p "$HOME/.config/fastfetch"
printf '{"modules":[]}\n' > "$HOME/.config/fastfetch/config-startup.jsonc"
case "$(getent passwd "$(id -un)" | cut -d: -f7)" in
    *zsh) banner_rc="$HOME/.zshrc" ;;
    *fish) banner_rc="$HOME/.config/fish/config.fish" ;;
    *) banner_rc="$HOME/.bashrc" ;;
esac
out="$("$HOME/.local/bin/darky-theme" banner on 2>&1)"; rc=$?
ck "darky-theme banner on adds the rc line" '[[ $rc -eq 0 ]] && grep -qF "fastfetch --config ~/.config/fastfetch/config-startup.jsonc" "$banner_rc"'
out="$("$HOME/.local/bin/darky-theme" banner status 2>&1)"; rc=$?
ck "darky-theme banner status reports on" '[[ $rc -eq 0 && "$out" == *"startup banner: on"* ]]'
out="$("$HOME/.local/bin/darky-theme" banner off 2>&1)"; rc=$?
ck "darky-theme banner off removes the rc line" '[[ $rc -eq 0 ]] && ! grep -q "config-startup.jsonc" "$banner_rc"'
out="$("$HOME/.local/bin/darky-theme" banner status 2>&1)"; rc=$?
ck "darky-theme banner status reports off" '[[ $rc -eq 0 && "$out" == *"startup banner: off"* ]]'

finish
