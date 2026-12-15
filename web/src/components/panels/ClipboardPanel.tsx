import React, { useCallback, useEffect, useState } from "react";
import { Search } from "lucide-react";
import { Callout } from "@lyco-team/lilyco-ui/openui";
import { useI18n } from "../../i18n";
import {
  ClipEntry,
  copyClipboardToOs,
  deleteClipboardItem,
  fetchClipboard,
  pushClipboard,
  syncOsClipboard,
  toggleClipboardPin,
} from "../../api/client";

export const ClipboardPanel: React.FC<{ platformOs: string }> = ({ platformOs }) => {
  const { t } = useI18n();
  const [clips, setClips] = useState<ClipEntry[]>([]);
  const [clipInput, setClipInput] = useState("");
  const [clipSearch, setClipSearch] = useState("");
  const [clipToast, setClipToast] = useState<string | null>(null);

  const reloadClips = useCallback(async (q = "") => {
    try {
      setClips(await fetchClipboard(q));
    } catch {
      /* backend starting */
    }
  }, []);

  useEffect(() => {
    void reloadClips();
  }, [reloadClips]);

  return (
            <section className="animate-panel space-y-6">
              <header>
                <p className="text-xs text-[var(--moji-muted)] uppercase">ARBOARD · SQLITE WAL</p>
                <h1 className="mt-1 text-[28px] font-semibold tracking-[-0.03em]">
                  {t("clipboard_title")}
                </h1>
              </header>

              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onClick={async () => {
                    try {
                      await syncOsClipboard();
                      await reloadClips();
                      setClipToast(t("clipboard_synced_toast"));
                    } catch (e) {
                      setClipToast(String(e));
                    }
                  }}
                  className="min-h-11 rounded-full bg-[var(--moji-text)] px-5 text-xs font-semibold text-[var(--moji-rail)]"
                >
                  {t("clipboard_pull")}
                </button>
                <div className="moji-search-pill flex flex-1 items-center gap-2 px-4">
                  <Search className="h-4 w-4 text-[var(--moji-muted)]" />
                  <input
                    value={clipSearch}
                    onChange={(e) => {
                      setClipSearch(e.target.value);
                      void reloadClips(e.target.value);
                    }}
                    placeholder={t("clipboard_filter_ph")}
                    className="min-h-11 min-w-0 flex-1 bg-transparent outline-none text-base sm:text-sm"
                  />
                </div>
              </div>

              {clipToast && (
                <Callout
                  variant="info"
                  title={t("clipboard_title_short")}
                  description={clipToast}
                />
              )}

              <form
                onSubmit={async (e) => {
                  e.preventDefault();
                  if (!clipInput.trim()) return;
                  await pushClipboard(clipInput.trim(), platformOs);
                  setClipInput("");
                  await reloadClips();
                }}
                className="moji-search-pill flex min-w-0 items-center gap-2 py-1 pr-1.5 pl-4"
              >
                <input
                  value={clipInput}
                  onChange={(e) => setClipInput(e.target.value)}
                  placeholder={t("clipboard_save_ph")}
                  className="min-h-11 min-w-0 flex-1 bg-transparent outline-none text-base sm:text-sm"
                />
                <button
                  type="submit"
                  className="min-h-11 rounded-full bg-[var(--moji-text)] px-4 text-xs font-semibold text-[var(--moji-rail)]"
                >
                  {t("clipboard_save")}
                </button>
              </form>

              <div className="divide-y divide-[var(--moji-line)] border-t border-b border-[var(--moji-line)]">
                {clips.map((c) => (
                  <div
                    key={c.id}
                    className="flex flex-wrap items-center justify-between gap-3 py-3 text-sm"
                  >
                    <span className="min-w-0 flex-1 break-all font-mono text-xs">
                      {c.pinned ? "📌 " : ""}
                      {c.content}
                    </span>
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        onClick={async () => {
                          await copyClipboardToOs(c.id).catch(() => {});
                          setClipToast(t("clipboard_copied_toast"));
                        }}
                        className="min-h-11 moji-pill-btn px-3 py-1 text-xs"
                      >
                        {t("clipboard_copy")}
                      </button>
                      <button
                        type="button"
                        onClick={async () => {
                          await toggleClipboardPin(c.id);
                          await reloadClips();
                        }}
                        className="min-h-11 moji-pill-btn px-3 py-1 text-xs"
                      >
                        {c.pinned ? t("clipboard_unpin") : t("clipboard_pin")}
                      </button>
                      <button
                        type="button"
                        onClick={async () => {
                          await deleteClipboardItem(c.id);
                          await reloadClips();
                        }}
                        className="min-h-11 moji-pill-btn px-2.5 py-1 text-xs"
                      >
                        ✕
                      </button>
                    </div>
                  </div>
                ))}
              </div>
      </section>
  );
};
