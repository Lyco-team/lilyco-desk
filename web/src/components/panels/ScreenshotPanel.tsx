import React, { useEffect, useState } from "react";
import { Callout, DotMatrixLoader } from "@lyco-team/lilyco-ui/openui";
import { useI18n } from "../../i18n";
import {
  MonitorSummary,
  ScreenshotResult,
  captureScreenshot,
  fetchMonitors,
} from "../../api/client";

export const ScreenshotPanel: React.FC = () => {
  const { t } = useI18n();
  const [monitors, setMonitors] = useState<MonitorSummary[]>([]);
  const [pinnedShots, setPinnedShots] = useState<ScreenshotResult[]>([]);
  const [shotBusy, setShotBusy] = useState(false);
  const [shotError, setShotError] = useState<string | null>(null);

  useEffect(() => {
    fetchMonitors()
      .then(setMonitors)
      .catch(() => {});
  }, []);

  const handleCapture = async (monitorIdx: number) => {
    setShotBusy(true);
    setShotError(null);
    try {
      const res = await captureScreenshot(monitorIdx);
      setPinnedShots((prev) => [res, ...prev].slice(0, 6));
    } catch (err) {
      setShotError(String(err));
    } finally {
      setShotBusy(false);
    }
  };

  return (
            <section className="animate-panel space-y-6">
              <header className="flex flex-wrap items-end justify-between gap-4">
                <div>
                  <p className="text-xs text-[var(--moji-muted)] uppercase">XCAP · SNOWSHOT PIN</p>
                  <h1 className="mt-1 text-[28px] font-semibold tracking-[-0.03em]">
                    {t("shot_title")}
                  </h1>
                </div>
                <div className="flex flex-wrap gap-2">
                  {(monitors.length > 0
                    ? monitors
                    : [{ id: 0, name: "Primary", width: 0, height: 0 }]
                  ).map((m) => (
                    <button
                      key={m.id}
                      type="button"
                      disabled={shotBusy}
                      onClick={() => handleCapture(m.id)}
                      className="min-h-11 rounded-full bg-[var(--moji-text)] px-4 text-xs font-semibold text-[var(--moji-rail)] disabled:opacity-40"
                    >
                      {shotBusy
                        ? t("shot_capturing")
                        : t("shot_capture_monitor", {
                            name: m.name,
                            dims: m.width ? `(${m.width}×${m.height})` : "",
                          })}
                    </button>
                  ))}
                </div>
              </header>

              {shotBusy && (
                <div className="moji-card flex items-center gap-3 px-4 py-3 text-xs text-[var(--moji-muted)]">
                  <DotMatrixLoader variant="compact" />
                  <span>{t("shot_loading")}</span>
                </div>
              )}

              {shotError && (
                <Callout variant="danger" title={t("shot_failed_title")} description={shotError} />
              )}

              <div className="grid gap-4 md:grid-cols-2">
                {pinnedShots.map((s, idx) => (
                  <div key={idx} className="moji-card overflow-hidden">
                    <div className="flex items-center justify-between border-b border-[var(--moji-line)] px-4 py-2 text-xs">
                      <span className="font-medium">
                        {s.monitor_name} ({s.width}×{s.height})
                      </span>
                      <a
                        href={s.data_url}
                        download={`lilyco-shot-${idx + 1}.png`}
                        className="text-[var(--moji-muted)] hover:text-[var(--moji-text)]"
                      >
                        {t("shot_download")}
                      </a>
                    </div>
                    <img src={s.data_url} alt={s.monitor_name} className="w-full object-contain" />
                  </div>
                ))}
              </div>
      </section>
  );
};
