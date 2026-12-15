#!/usr/bin/env bash
# 真实启动 AppImage：等到原生窗口标题出现、日志打印回环端口，再校验 / 返回 HTML。
# 用法：xvfb-run -a bash packaging/test-linux.sh
set -euo pipefail
tmp=${RUNNER_TEMP:-/var/tmp}
mkdir -p "$tmp"
export DESK_HOME="$tmp/lilyco-desk-test" GDK_BACKEND=x11
./Lilyco-Desk-*-linux-x86_64.AppImage --appimage-extract-and-run >"$tmp/gui.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true' EXIT
for _ in {1..40}; do
  if xdotool search --onlyvisible --name 'Lilyco Desk' >/dev/null 2>&1; then
    port=$(sed -nE 's|.*127.0.0.1:([0-9]+).*|\1|p' "$tmp/gui.log" | head -1)
    test -n "$port"
    curl -fsS "http://127.0.0.1:$port/" | grep -qi '<html'
    curl -fsS "http://127.0.0.1:$port/api/boot" | grep -q '"name":"lilyco-desk"'
    echo "[gui-smoke] window=Lilyco Desk port=$port ok"
    exit 0
  fi
  sleep 1
done
cat "$tmp/gui.log"
echo "[gui-smoke] 未发现 Lilyco Desk 窗口" >&2
exit 1
