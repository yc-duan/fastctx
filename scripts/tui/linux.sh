#!/bin/bash
# The terminal interface on Linux as a user runs it, in one sitting (WSL
# stops what runs in the background once no session holds it): a node of
# the kernel given joins a network with the code given, the interface is
# played in tmux, first asking for its language and turning the workbench
# on, then with tmux's 256 colours, with 24-bit colour, and over ssh to this
# same machine; then the node is taken off again. Run as root, in a
# distribution of its own for tests.
#   linux.sh <kernel> <code> [out-dir]
# TUI_LINUX_ROOT is where the node lives meanwhile (/root/tui-lin).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
kernel=$1 code=$2
out=$(realpath -m "${3:-linux-out}")
R=${TUI_LINUX_ROOT:-/root/tui-lin}
export FASTCTX_HOME=$R/world
rm -rf "$out" && mkdir -p "$out"
log() { echo "$(date -u +%H:%M:%S) $*" | tee -a "$out/runs.log"; }
[ -e "$R" ] && { log "$R is there already"; exit 1; }
mkdir -p "$R/world"
cp "$kernel" "$R/fastctx" && chmod +x "$R/fastctx"
timeout 120 "$R/fastctx" login --token "$code" --name tui-lin > "$out/login.txt" 2>&1
log "login exit $?"
for try in $(seq 1 30); do
  timeout 20 "$R/fastctx" nodes > "$out/nodes.txt" 2>&1 && grep -q tui-lin "$out/nodes.txt" && break
  sleep 2
done
D="python3 $here/tmux_drive.py"
S=$here/screens
$D "$S/l-lang.txt" "$out/tmux-lang" 120x40 -- env LANG=zh_CN.UTF-8 COLORTERM=truecolor FASTCTX_HOME="$R/world" "$R/fastctx" ui > "$out/tmux-lang.log" 2>&1
log "tmux first sight exit $?"
$D "$S/l0-zh.txt" "$out/tmux-256" 120x40 -- env LANG=C.UTF-8 FASTCTX_HOME="$R/world" "$R/fastctx" ui > "$out/tmux-256.log" 2>&1
log "tmux 256 colours exit $?"
$D "$S/l0-zh.txt" "$out/tmux-true" 120x40 -- env LANG=C.UTF-8 COLORTERM=truecolor FASTCTX_HOME="$R/world" "$R/fastctx" ui > "$out/tmux-true.log" 2>&1
log "tmux 24-bit exit $?"
# ssh to this same machine, keyed for this sitting only, on a free port.
mkdir -p /run/sshd
ssh-keygen -q -t ed25519 -N '' -f "$R/key"
cp "$R/key.pub" "$R/authorized_keys"
port=$(for port in $(seq 22122 22140); do ss -ltn | grep -q ":$port " || { echo "$port"; break; }; done)
cat > "$R/sshd_config" <<CONF
Port $port
ListenAddress 127.0.0.1
HostKey /etc/ssh/ssh_host_ed25519_key
AuthorizedKeysFile $R/authorized_keys
PermitRootLogin prohibit-password
PasswordAuthentication no
KbdInteractiveAuthentication no
UsePAM no
StrictModes no
PidFile $R/sshd.pid
CONF
/usr/sbin/sshd -f "$R/sshd_config" -E "$R/sshd.log"
sleep 1
$D "$S/l0-zh.txt" "$out/ssh" 120x40 -- ssh -t -p "$port" -i "$R/key" -o StrictHostKeyChecking=no \
  -o UserKnownHostsFile=/dev/null root@127.0.0.1 "LANG=C.UTF-8 FASTCTX_HOME=$R/world $R/fastctx ui" > "$out/ssh.log" 2>&1
log "ssh on port $port exit $?"
[ -f "$R/sshd.pid" ] && kill "$(cat "$R/sshd.pid")" 2>/dev/null
timeout 120 "$R/fastctx" service node uninstall --dir "$R/world" > "$out/uninstall.txt" 2>&1
log "uninstall exit $?"
for pid in $(pgrep -f "$R/" || true); do kill -9 "$pid" 2>/dev/null; done
rm -rf "$R"
log "services left: $(systemctl list-units --all 'fastctx-service-node-*' --no-legend | wc -l)"
