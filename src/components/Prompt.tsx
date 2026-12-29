import { useState } from "react";
import { Field, Modal, Spinner } from "./ui";

export type PField = { key: string; label: string; type?: "text" | "checkbox" | "select" | "textarea"; options?: string[]; placeholder?: string; initial?: string | boolean; hint?: string };

export default function Prompt({ title, fields, submit = "OK", onSubmit, onClose, danger }: {
  title: string; fields: PField[]; submit?: string; danger?: boolean; onClose: () => void;
  onSubmit: (v: Record<string, string | boolean>) => Promise<void>;
}) {
  const [v, setV] = useState<Record<string, string | boolean>>(() => Object.fromEntries(fields.map((f) => [f.key, f.initial ?? (f.type === "checkbox" ? false : f.type === "select" ? f.options?.[0] ?? "" : "")])));
  const [busy, setBusy] = useState(false);
  const go = async () => { setBusy(true); try { await onSubmit(v); } finally { setBusy(false); } };
  return (
    <Modal title={title} onClose={onClose} width={460}
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className={`btn ${danger ? "btn-danger" : "btn-primary"}`} disabled={busy} onClick={go}>{busy && <Spinner />}{submit}</button></>}>
      <form className="space-y-3" onSubmit={(e) => { e.preventDefault(); go(); }}>
        {fields.map((f, i) => f.type === "checkbox" ? (
          <label key={f.key} className="flex items-center gap-2"><input type="checkbox" checked={!!v[f.key]} onChange={(e) => setV({ ...v, [f.key]: e.target.checked })} />{f.label}</label>
        ) : (
          <Field key={f.key} label={f.label} hint={f.hint}>
            {f.type === "select" ? <select className="input" value={String(v[f.key])} onChange={(e) => setV({ ...v, [f.key]: e.target.value })}>{f.options?.map((o) => <option key={o}>{o}</option>)}</select>
              : f.type === "textarea" ? <textarea className="input mono h-40" value={String(v[f.key])} placeholder={f.placeholder} onChange={(e) => setV({ ...v, [f.key]: e.target.value })} autoFocus={i === 0} />
              : <input className="input" value={String(v[f.key])} placeholder={f.placeholder} onChange={(e) => setV({ ...v, [f.key]: e.target.value })} autoFocus={i === 0} />}
          </Field>
        ))}
        <button type="submit" className="hidden" />
      </form>
    </Modal>
  );
}
