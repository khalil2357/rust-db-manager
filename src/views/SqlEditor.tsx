import { useCallback, useEffect, useRef, useState } from "react";
import { History, Lock, Pencil, Play, Trash2 } from "lucide-react";
import { api, errText } from "../api";
import type { ConnInfo, HistoryEntry, QueryResult } from "../types";
import { Spinner } from "../components/ui";
import DataGrid from "../components/DataGrid";
import { highlight } from "../components/Highlight";

const PLACEHOLDER = {
  sql: "SELECT * FROM my_table WHERE id = $1;   -- use $1 (PostgreSQL) or ? (MySQL/SQLite) with parameters below",
  redis: 'GET mykey          -- one command per run, "quoted args" supported, ? binds parameters',
  mongo: '{ "find": "collection", "filter": { }, "limit": 20 }',
};

export default function SqlEditor({ conn, db }: { conn: ConnInfo; db: string | null }) {
  const lang = conn.capabilities.editor_language;
  const [text, setText] = useState("");
  const [params, setParams] = useState("");
  const [showParams, setShowParams] = useState(false);
  const [res, setRes] = useState<QueryResult | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [hist, setHist] = useState<HistoryEntry[]>([]);
  const [showHist, setShowHist] = useState(false);
  const pre = useRef<HTMLPreElement>(null);

  const loadHist = useCallback(() => api.history(conn.id).then(setHist).catch(() => {}), [conn.id]);
  useEffect(() => { loadHist(); }, [loadHist]);

  const run = useCallback(async () => {
    if (!text.trim() || busy) return;
    setBusy(true); setErr(null);
    try {
      const p = params.trim() ? params.split("\n").map((l) => (l.trim().toUpperCase() === "NULL" ? null : l)) : [];
      setRes(await api.execute(conn.id, db, text, p));
    } catch (e) { setErr(errText(e)); setRes(null); } finally { setBusy(false); loadHist(); }
  }, [text, params, busy, conn.id, db, loadHist]);

  return (
    <div className="flex h-full min-h-0">
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex items-center gap-2 border-b border-line px-4 py-2">
          <button className="btn btn-primary" onClick={run} disabled={busy || !text.trim()}>{busy ? <Spinner /> : <Play size={14} />}Run<span className="opacity-70">⌘↵</span></button>
          <button className="btn" onClick={() => setShowParams(!showParams)}>Parameters</button>
          <button className="btn" onClick={() => setShowHist(!showHist)}><History size={14} />History</button>
          <div className="flex-1" />
          {db && <span className="chip">{db}</span>}
          <span className={`chip ${conn.read_only ? "!text-warn" : ""}`}>{conn.read_only ? <><Lock size={10} />read-only</> : <><Pencil size={10} />read / write</>}</span>
        </div>
        <div className="relative h-[42%] min-h-[140px] border-b border-line bg-panel">
          <pre ref={pre} aria-hidden className="mono pointer-events-none absolute inset-0 m-0 overflow-hidden whitespace-pre-wrap break-words p-4 leading-[1.6]">{highlight(text, lang)}{"\n"}</pre>
          <textarea className="mono absolute inset-0 h-full w-full resize-none bg-transparent p-4 leading-[1.6] text-transparent caret-[var(--text)] outline-none" spellCheck={false} value={text}
            placeholder={PLACEHOLDER[lang]} onChange={(e) => setText(e.target.value)}
            onScroll={(e) => { if (pre.current) { pre.current.scrollTop = e.currentTarget.scrollTop; } }}
            onKeyDown={(e) => { if ((e.metaKey || e.ctrlKey) && e.key === "Enter") { e.preventDefault(); run(); } }} />
        </div>
        {showParams && (
          <div className="border-b border-line px-4 py-2">
            <div className="mb-1 text-[11px] text-muted">One value per line, bound to {lang === "sql" ? "$1, $2… / ?" : "?"} placeholders. Write NULL for null.{conn.engine === "postgres" ? " Types: int, float, bool, text, uuid, json. For others write $1::text::numeric." : ""}</div>
            <textarea className="input mono h-20" value={params} onChange={(e) => setParams(e.target.value)} />
          </div>
        )}
        <div className="flex items-center gap-3 px-4 py-1.5 text-[12px] text-muted">
          {res && <><span>{res.rows.length} row{res.rows.length === 1 ? "" : "s"}{res.truncated ? " (truncated — limit reached)" : ""}</span>{res.affected != null && <span>{res.affected} affected</span>}<span>{res.duration_ms} ms</span>{res.message && <span>{res.message}</span>}</>}
          {!res && !err && <span>Results appear here.</span>}
        </div>
        <div className="min-h-0 flex-1 overflow-auto">
          {err && <div className="m-4 select-text whitespace-pre-wrap rounded-lg bg-danger/10 p-3 text-danger">{err}</div>}
          {res && res.columns.length > 0 && <DataGrid columns={res.columns.map((c) => c.name)} rows={res.rows} />}
        </div>
      </div>
      {showHist && (
        <aside className="flex w-72 shrink-0 flex-col border-l border-line bg-panel">
          <div className="flex items-center justify-between border-b border-line px-3 py-2"><b>History</b>
            <button className="btn btn-ghost !p-1" title="Clear" onClick={async () => { await api.clearHistory(conn.id); loadHist(); }}><Trash2 size={14} /></button></div>
          <div className="flex-1 overflow-auto">
            {hist.map((h) => (
              <button key={h.id} onClick={() => setText(h.text)} className="block w-full border-b border-line px-3 py-2 text-left hover:bg-panel2">
                <div className="mono line-clamp-2 break-all">{h.text}</div>
                <div className={`mt-1 text-[11px] ${h.ok ? "text-muted" : "text-danger"}`}>{new Date(h.at_ms).toLocaleTimeString()} · {h.duration_ms} ms{h.ok ? "" : " · failed"}</div>
              </button>
            ))}
            {!hist.length && <div className="p-3 text-muted">Nothing yet.</div>}
          </div>
        </aside>
      )}
    </div>
  );
}
