import { useCallback, useEffect, useRef, useState } from "react";
import { CheckCircle2, History, Trash2, XCircle } from "lucide-react";
import { api, errText } from "../api";
import { setPos, useCmd } from "../cmd";
import type { ConnInfo, HistoryEntry, QueryResult } from "../types";
import { Spinner } from "../components/ui";
import DataGrid from "../components/DataGrid";
import { highlight } from "../components/Highlight";

const PLACEHOLDER = {
  sql: "",
  redis: "",
  mongo: "",
};
const fmtTime = (ms: number) => { const s = Math.floor(ms / 1000); return `${String(Math.floor(s / 3600)).padStart(2, "0")}:${String(Math.floor(s / 60) % 60).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`; };

export default function SqlEditor({ conn, db, active }: { conn: ConnInfo; db: string | null; active: boolean }) {
  const lang = conn.capabilities.editor_language;
  const [text, setText] = useState("");
  const [params, setParams] = useState("");
  const [showParams, setShowParams] = useState(false);
  const [res, setRes] = useState<QueryResult | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [bottom, setBottom] = useState<"results" | "messages" | "history">("results");
  const [hist, setHist] = useState<HistoryEntry[]>([]);
  const pre = useRef<HTMLPreElement>(null);
  const gut = useRef<HTMLDivElement>(null);
  const ta = useRef<HTMLTextAreaElement>(null);

  const loadHist = useCallback(() => api.history(conn.id).then(setHist).catch(() => {}), [conn.id]);
  useEffect(() => { loadHist(); }, [loadHist]);

  const run = useCallback(async () => {
    if (!text.trim() || busy) return;
    setBusy(true); setErr(null);
    try {
      const p = params.trim() ? params.split("\n").map((l) => (l.trim().toUpperCase() === "NULL" ? null : l)) : [];
      const r = await api.execute(conn.id, db, text, p);
      setRes(r); setBottom(r.columns.length ? "results" : "messages");
    } catch (e) { setErr(errText(e)); setRes(null); setBottom("messages"); } finally { setBusy(false); loadHist(); }
  }, [text, params, busy, conn.id, db, loadHist]);
  useCmd((c) => { if (c === "execute" && active) run(); });

  const lines = text.split("\n").length;
  const caret = () => { const t = ta.current; if (!t) return; const before = t.value.slice(0, t.selectionStart).split("\n"); setPos(before.length, before[before.length - 1].length + 1); };
  useEffect(() => { if (active) caret(); }, [active]); // eslint-disable-line
  const rows = res?.rows.length ?? 0;
  const msg = err ? err : res ? (res.columns.length ? `Query executed successfully.${res.truncated ? " (row limit reached)" : ""}` : `Command(s) completed successfully.${res.affected != null ? `\n(${res.affected} row(s) affected)` : ""}${res.message ? "\n" + res.message : ""}`) : "";

  return (
    <div className="flex h-full min-h-0 flex-col bg-panel">
      <div className="relative flex min-h-[120px] flex-[5] border-b border-line">
        <div ref={gut} className="mono w-10 shrink-0 select-none overflow-hidden bg-bg py-2 pr-1.5 text-right leading-[1.55] text-muted">{Array.from({ length: Math.max(lines, 1) }, (_, i) => <div key={i}>{i + 1}</div>)}</div>
        <div className="relative min-w-0 flex-1">
          <pre ref={pre} aria-hidden className="mono pointer-events-none absolute inset-0 m-0 overflow-hidden whitespace-pre-wrap break-words p-2 leading-[1.55]">{highlight(text, lang)}{"\n"}</pre>
          <textarea ref={ta} className="mono absolute inset-0 h-full w-full resize-none bg-transparent p-2 leading-[1.55] text-transparent caret-[var(--text)] outline-none" spellCheck={false} value={text}
            placeholder={PLACEHOLDER[lang]} onChange={(e) => { setText(e.target.value); caret(); }} onKeyUp={caret} onClick={caret}
            onScroll={(e) => { if (pre.current) pre.current.scrollTop = e.currentTarget.scrollTop; if (gut.current) gut.current.scrollTop = e.currentTarget.scrollTop; }}
            onKeyDown={(e) => { if ((e.metaKey || e.ctrlKey) && e.key === "Enter") { e.preventDefault(); e.stopPropagation(); run(); } }} />
        </div>
      </div>
      <div className="flex items-end gap-0.5 border-b border-line bg-bg px-1 pt-1">
        {([["results", "Results"], ["messages", "Messages"], ["history", "History"]] as const).map(([k, l]) => (
          <button key={k} onClick={() => setBottom(k)} className={`px-3 py-[2px] ${bottom === k ? "border border-b-0 border-line bg-panel" : "text-muted"}`}>{l}</button>
        ))}
        <div className="flex-1" />
        <button className={`tbtn ${showParams ? "!bg-[var(--sel)]" : ""}`} onClick={() => setShowParams(!showParams)}>Parameters</button>
        {busy && <Spinner />}
      </div>
      {showParams && (
        <div className="border-b border-line bg-bg px-2 py-1.5">
          <div className="mb-1 text-[11px] text-muted">One value per line, bound to {lang === "sql" ? "$1, $2… / ?" : "?"} placeholders. NULL for null.{conn.engine === "postgres" ? " Types: int, float, bool, text, uuid, json — otherwise write $1::text::numeric." : ""}</div>
          <textarea className="input mono h-16" value={params} onChange={(e) => setParams(e.target.value)} />
        </div>
      )}
      <div className="min-h-0 flex-[4] overflow-auto">
        {bottom === "results" && (res && res.columns.length > 0 ? <DataGrid rowNumbers columns={res.columns.map((c) => c.name)} rows={res.rows} /> : <div className="p-3 text-muted">{res ? "No result set." : "Press Execute (⌘↵) to run the query."}</div>)}
        {bottom === "messages" && <pre className={`select-text whitespace-pre-wrap p-3 mono ${err ? "text-danger" : ""}`}>{msg || "No messages."}</pre>}
        {bottom === "history" && (
          <div>
            <div className="flex justify-end border-b border-line p-1"><button className="tbtn" onClick={async () => { await api.clearHistory(conn.id); loadHist(); }}><Trash2 size={13} />Clear</button></div>
            {hist.map((h) => (
              <button key={h.id} onClick={() => { setText(h.text); setBottom("results"); }} className="flex w-full items-start gap-2 border-b border-line px-3 py-1 text-left hover:bg-[var(--sel)]">
                <History size={13} className="mt-0.5 shrink-0 text-muted" /><span className="mono line-clamp-1 flex-1 break-all">{h.text}</span>
                <span className={`shrink-0 ${h.ok ? "text-muted" : "text-danger"}`}>{new Date(h.at_ms).toLocaleTimeString()} · {h.duration_ms} ms</span>
              </button>))}
            {!hist.length && <div className="p-3 text-muted">Nothing yet.</div>}
          </div>
        )}
      </div>
      <div className="flex h-[22px] shrink-0 items-center gap-4 border-t border-line bg-[#fff8dc] px-2 text-[#000] dark:bg-[#3a3a1d] dark:text-[#f0f0f0]">
        {err ? <XCircle size={14} className="text-danger" /> : <CheckCircle2 size={14} className="text-ok" />}
        <span className="flex-1 truncate">{err ? "Query failed." : res ? (res.columns.length ? "Query executed successfully." : "Command(s) completed successfully.") : "Ready"}</span>
        <span>{conn.name}</span><span>{db ?? ""}</span><span>{fmtTime(res?.duration_ms ?? 0)}</span><span>{rows} rows</span>
      </div>
    </div>
  );
}
