#!/usr/bin/env bash
# 真实启动 AppImage：等到原生窗口标题出现、日志打印回环端口，再校验 /、/api/boot
# 与置顶桌宠 sidecar（desk-overlay）能从 AppImage 内被拉起并出现独立窗口。
# 用法：xvfb-run -a bash packaging/test-linux.sh
set -euo pipefail
tmp=${RUNNER_TEMP:-/var/tmp}
mkdir -p "$tmp"
export DESK_HOME="$tmp/lilyco-desk-test" GDK_BACKEND=x11
./Lilyco-Desk-*-linux-x86_64.AppImage --appimage-extract-and-run >"$tmp/gui.log" 2>&1 &
pid=$!
cleanup() {
  pkill -f 'desk-overlay' 2>/dev/null || true
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
}
trap cleanup EXIT
for _ in {1..40}; do
  if xdotool search --onlyvisible --name 'Lilyco Desk' >/dev/null 2>&1; then
    port=$(sed -nE 's|.*127.0.0.1:([0-9]+).*|\1|p' "$tmp/gui.log" | head -1)
    test -n "$port"
    curl -fsS "http://127.0.0.1:$port/" | grep -qi '<html'
    curl -fsS "http://127.0.0.1:$port/api/boot" | grep -q '"name":"lilyco-desk"'

    # 置顶桌宠 sidecar：通过正式 API 拉起，验证进程与透明窗口真实出现
    curl -fsS -X POST "http://127.0.0.1:$port/api/pet/overlay/launch" \
      -H 'Content-Type: application/json' \
      -d "{\"operator_id\":\"char_002_amiya\",\"ui_url\":\"http://127.0.0.1:$port\"}" | grep -q '"ok":true'
    pet_ok=0
    for _ in {1..20}; do
      if xdotool search --onlyvisible --name 'Lilyco Desk Pet' >/dev/null 2>&1; then
        pet_ok=1
        break
      fi
      sleep 0.5
    done
    [ "$pet_ok" = 1 ] || { echo "[gui-smoke] 置顶桌宠窗口未出现" >&2; cat "$tmp/gui.log"; exit 1; }
    echo "[gui-smoke] window=Lilyco Desk port=$port overlay=Lilyco Desk Pet ok"
    exit 0
  fi
  sleep 1
done
cat "$tmp/gui.log"
echo "[gui-smoke] 未发现 Lilyco Desk 窗口" >&2
exit 1
