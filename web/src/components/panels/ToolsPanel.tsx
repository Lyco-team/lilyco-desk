import React, { useState } from "react";
import { Terminal } from "lucide-react";
import { BarChartCondensed, DotMatrixLoader } from "@lyco-team/lilyco-ui/openui";
import { useI18n } from "../../i18n";
import { AccelReport, runAccelProbe, runChsrcMirror } from "../../api/client";

const CHSRC_TARGETS = [
  "cargo",
  "rustup",
  "pip",
  "npm",
  "pnpm",
  "go",
  "docker",
  "brew",
  "apt",
  "ubuntu",
  "arch",
  "conda",
  "flutter",
];

export const ToolsPanel: React.FC = () => {
  const { t } = useI18n();
  const [accelReport, setAccelReport] = useState<AccelReport | null>(null);
  const [probing, setProbing] = useState(false);
  const [chsrcAction, setChsrcAction] = useState("ls");
  const [chsrcTarget, setChsrcTarget] = useState("cargo");
  const [chsrcLog, setChsrcLog] = useState("");

  const handleChsrc = async () => {
    setChsrcLog(`Running chsrc ${chsrcAction} ${chsrcTarget}...`);
    try {
      const res = await runChsrcMirror(chsrcAction, chsrcTarget);
      setChsrcLog(`[exit=${res.exit_code}]\n${res.stdout || "OK"}`);
    } catch (err) {
      setChsrcLog(String(err));
    }
  };

  return (
            <section className="animate-panel space-y-8">
              <header>
                <p className="text-xs text-[var(--moji-muted)] uppercase">
                  DIRECT-IP RACE · CHSRC SIDECAR
                </p>
                <h1 className="mt-1 text-[28px] font-semibold tracking-[-0.03em]">
                  {t("tools_title")}
                </h1>
              </header>

              <div className="grid gap-6 md:grid-cols-2">
                <div className="moji-card space-y-4 p-5">
                  <div className="flex items-center justify-between">
                    <h2 className="text-sm font-semibold">{t("accel_title")}</h2>
                    <button
                      type="button"
                      disabled={probing}
                      onClick={async () => {
                        setProbing(true);
                        try {
                          setAccelReport(await runAccelProbe());
                        } finally {
                          setProbing(false);
                        }
                      }}
                      className="min-h-11 rounded-full bg-[var(--moji-text)] px-4 text-xs font-semibold text-[var(--moji-rail)] disabled:opacity-40"
                    >
                      {probing ? t("accel_probing") : t("accel_race")}
                    </button>
                  </div>

                  {probing && (
                    <div className="flex items-center gap-3 py-2 text-xs text-[var(--moji-muted)]">
                      <DotMatrixLoader variant="compact" />
                      <span>{t("accel_probing_desc")}</span>
                    </div>
                  )}

                  {accelReport && (
                    <div className="space-y-3">
                      <div className="rounded-xl border border-[var(--moji-line)] bg-[var(--moji-canvas)] p-3">
                        <BarChartCondensed
                          data={accelReport.results.map((r: { id: string; label: string; latency_ms: number | null }) => ({
                            node: r.label.split(" ")[0] ?? r.id,
                            latencyMs: r.latency_ms ?? 0,
                          }))}
                          categoryKey="node"
                          height={170}
                        />
                      </div>
                      <pre className="overflow-x-auto rounded-xl border border-[var(--moji-line)] bg-[var(--moji-canvas)] p-3 font-mono text-[11px] text-[var(--moji-muted)]">
                        {accelReport.hosts_block}
                      </pre>
                    </div>
                  )}
                </div>

                <div className="moji-card space-y-4 p-5">
                  <div className="flex items-center gap-2">
                    <Terminal className="h-4 w-4 text-[var(--moji-muted)]" />
                    <h2 className="text-sm font-semibold">{t("chsrc_title")}</h2>
                  </div>
                  <div className="grid grid-cols-2 gap-2">
                    <select
                      value={chsrcAction}
                      onChange={(e) => setChsrcAction(e.target.value)}
                      className="moji-control min-h-11 rounded-xl px-3 text-base sm:text-sm"
                    >
                      <option value="ls">{t("chsrc_opt_ls")}</option>
                      <option value="measure">{t("chsrc_opt_measure")}</option>
                      <option value="get">{t("chsrc_opt_get")}</option>
                      <option value="set">{t("chsrc_opt_set")}</option>
                      <option value="reset">{t("chsrc_opt_reset")}</option>
                    </select>
                    <select
                      value={chsrcTarget}
                      onChange={(e) => setChsrcTarget(e.target.value)}
                      className="moji-control min-h-11 rounded-xl px-3 text-base sm:text-sm"
                    >
                      {CHSRC_TARGETS.map((tgt) => (
                        <option key={tgt} value={tgt}>
                          {tgt}
                        </option>
                      ))}
                    </select>
                  </div>
                  <button
                    type="button"
                    onClick={handleChsrc}
                    className="min-h-11 w-full rounded-full bg-[var(--moji-text)] px-4 text-xs font-semibold text-[var(--moji-rail)]"
                  >
                    {t("chsrc_run", {
                      action: chsrcAction,
                      target: chsrcAction === "ls" ? "" : chsrcTarget,
                    })}
                  </button>
                  {chsrcLog && (
                    <pre className="max-h-64 overflow-auto rounded-xl border border-[var(--moji-line)] bg-[var(--moji-canvas)] p-3 font-mono text-[11px] whitespace-pre-wrap text-[var(--moji-muted)]">
                      {chsrcLog}
                    </pre>
                  )}
                </div>
              </div>
      </section>
  );
};
