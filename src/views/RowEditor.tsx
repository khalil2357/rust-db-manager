import { useState } from "react";
import type { Cell, ColumnInfo } from "../types";
import { Modal, Spinner } from "../components/ui";
import { cellText } from "../components/DataGrid";

type St = { text: string; isNull: boolean };

/** Insert/edit dialog. Only changed fields are sent on edit. */
export default function RowEditor({ mode, columns, names, row, document: isDoc, onSubmit, onClose }: {
  mode: "insert" | "edit"; columns: ColumnInfo[]; names: string[]; row?: Cell[]; document?: boolean;
  onSubmit: (values: Record<string, unknown>) => Promise<void>; onClose: () => void;
}) {
  const cols: ColumnInfo[] = columns.length ? columns : names.map((n) => ({ name: n, data_type: "", nullable: true, default: null, primary_key: false, extra: null }));
  const orig = (n: string) => (row ? row[names.indexOf(n)] : undefined);
  const [st, setSt] = useState<Record<string, St>>(() => Object.fromEntries(cols.map((c) => { const o = orig(c.name); return [c.name, { text: cellText(o ?? null), isNull: mode === "edit" && o === null }]; })));
  const [json, setJson] = useState("{\n  \n}");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const loose = (s: string): unknown => { try { return JSON.parse(s); } catch { return s; } };

  const submit = async () => {
    setBusy(true); setErr("");
    try {
      if (isDoc && mode === "insert") { await onSubmit({ _json: json }); return; }
      const out: Record<string, unknown> = {};
      for (const c of cols) {
        const s = st[c.name]; const o = orig(c.name);
        if (mode === "edit") {
          if (c.primary_key && !isDoc) continue;
          const changed = s.isNull ? o !== null : cellText(o ?? null) !== s.text || (o === null && !s.isNull);
          if (!changed) continue;
          out[c.name] = s.isNull ? null : isDoc ? loose(s.text) : s.text;
        } else {
          if (s.isNull) { out[c.name] = null; continue; }
          if (s.text === "" && (c.default || c.extra || c.nullable)) continue;
          out[c.name] = isDoc ? loose(s.text) : s.text;
        }
      }
      await onSubmit(out);
    } catch (e) { setErr(e instanceof Error ? e.message : String(e)); } finally { setBusy(false); }
  };

  return (
    <Modal title={mode === "insert" ? "Insert row" : "Edit row"} onClose={onClose} width={600}
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn btn-primary" disabled={busy} onClick={submit}>{busy && <Spinner />}{mode === "insert" ? "Insert" : "Save changes"}</button></>}>
      {isDoc && mode === "insert" ? (
        <textarea className="input mono h-72" value={json} onChange={(e) => setJson(e.target.value)} spellCheck={false} />
      ) : (
        <div className="space-y-2.5">
          {cols.map((c) => {
            const s = st[c.name];
            const lock = mode === "edit" && c.primary_key && !isDoc;
            return (
              <div key={c.name} className="grid grid-cols-[150px_1fr_auto] items-start gap-3">
                <div className="pt-1.5"><div className="truncate font-medium" title={c.name}>{c.name}{c.primary_key && <span className="ml-1 text-warn">🔑</span>}</div><div className="mono truncate text-[10.5px] text-muted" title={c.data_type}>{c.data_type}</div></div>
                <textarea rows={1} className="input mono resize-y" disabled={s.isNull || lock} value={s.isNull ? "" : s.text} placeholder={s.isNull ? "NULL" : c.default ? `default: ${c.default}` : ""}
                  onChange={(e) => setSt({ ...st, [c.name]: { text: e.target.value, isNull: false } })} />
                <label className="flex items-center gap-1 pt-1.5 text-[11px] text-muted"><input type="checkbox" disabled={lock || (!c.nullable && !isDoc)} checked={s.isNull} onChange={(e) => setSt({ ...st, [c.name]: { ...s, isNull: e.target.checked } })} />NULL</label>
              </div>
            );
          })}
        </div>
      )}
      {err && <div className="mt-3 select-text whitespace-pre-wrap rounded-lg bg-danger/10 p-2.5 text-danger">{err}</div>}
    </Modal>
  );
}
