import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { Database, HardDrive, Leaf, Zap, X, MoreHorizontal, Loader2, CheckCircle2, AlertTriangle } from "lucide-react";
import type { Engine } from "../types";

export const ENGINES: Record<Engine, { label: string; color: string; Icon: typeof Database }> = {
  postgres: { label: "PostgreSQL", color: "#336791", Icon: Database },
  mysql: { label: "MySQL", color: "#e48e00", Icon: Database },
  mariadb: { label: "MariaDB", color: "#0f8b8d", Icon: Database },
  sqlite: { label: "SQLite", color: "#0f80cc", Icon: HardDrive },
  redis: { label: "Redis / Valkey", color: "#d82c20", Icon: Zap },
  mongodb: { label: "MongoDB", color: "#13aa52", Icon: Leaf },
};

export function EngineIcon({ engine, size = 40 }: { engine: Engine; size?: number }) {
  const { color, Icon } = ENGINES[engine];
  return (
    <div style={{ width: size, height: size, background: `linear-gradient(145deg, ${color}, color-mix(in srgb, ${color} 70%, #000))`, borderRadius: size * 0.28 }} className="grid place-items-center shrink-0 text-white shadow-sm">
      <Icon size={size * 0.5} strokeWidth={2} />
    </div>
  );
}

export function Spinner({ size = 16 }: { size?: number }) { return <Loader2 size={size} className="animate-spin text-muted" />; }

export function Modal({ title, onClose, children, width = 520, footer }: { title: string; onClose: () => void; children: ReactNode; width?: number; footer?: ReactNode }) {
  useEffect(() => {
    const h = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, [onClose]);
  return (
    <div className="fixed inset-0 z-50 grid place-items-center bg-black/35 backdrop-blur-[2px]" onMouseDown={onClose}>
      <div className="card pop flex max-h-[88vh] flex-col" style={{ width, maxWidth: "94vw" }} onMouseDown={(e) => e.stopPropagation()}>
        <div className="flex items-center justify-between border-b border-line px-5 py-3.5">
          <h2 className="text-[15px] font-semibold">{title}</h2>
          <button className="btn btn-ghost !p-1" onClick={onClose} aria-label="Close"><X size={16} /></button>
        </div>
        <div className="overflow-auto px-5 py-4">{children}</div>
        {footer && <div className="flex justify-end gap-2 border-t border-line px-5 py-3">{footer}</div>}
      </div>
    </div>
  );
}

/** Destructive-action confirmation. `requireText` forces the user to type a name first. */
export function Confirm({ title, body, confirmLabel = "Delete", requireText, onConfirm, onClose }: { title: string; body: ReactNode; confirmLabel?: string; requireText?: string; onConfirm: () => Promise<void> | void; onClose: () => void }) {
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const ok = !requireText || typed === requireText;
  return (
    <Modal title={title} onClose={onClose} width={440}
      footer={<><button className="btn" onClick={onClose}>Cancel</button>
        <button className="btn btn-danger" disabled={!ok || busy} onClick={async () => { setBusy(true); try { await onConfirm(); } finally { setBusy(false); } }}>{busy && <Spinner />}{confirmLabel}</button></>}>
      <div className="flex gap-3"><AlertTriangle className="mt-0.5 shrink-0 text-danger" size={20} /><div className="space-y-3"><div>{body}</div>
        {requireText && <div><div className="mb-1 text-muted">Type <b className="mono text-text">{requireText}</b> to confirm</div><input className="input mono" value={typed} onChange={(e) => setTyped(e.target.value)} autoFocus /></div>}
      </div></div>
    </Modal>
  );
}

export function Menu({ items }: { items: ({ label: string; onClick: () => void; danger?: boolean; disabled?: boolean } | "sep")[] }) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const h = (e: MouseEvent) => { if (!ref.current?.contains(e.target as Node)) setOpen(false); };
    window.addEventListener("mousedown", h);
    return () => window.removeEventListener("mousedown", h);
  }, [open]);
  return (
    <div className="relative" ref={ref}>
      <button className="btn btn-ghost !p-1" onClick={(e) => { e.stopPropagation(); setOpen(!open); }} aria-label="More"><MoreHorizontal size={16} /></button>
      {open && (
        <div className="card pop absolute right-0 z-40 mt-1 min-w-40 p-1">
          {items.map((it, i) => it === "sep" ? <div key={i} className="my-1 h-px bg-line" /> : (
            <button key={i} disabled={it.disabled} className={`block w-full rounded-md px-3 py-1.5 text-left hover:bg-panel2 disabled:opacity-40 ${it.danger ? "text-danger" : ""}`}
              onClick={(e) => { e.stopPropagation(); setOpen(false); it.onClick(); }}>{it.label}</button>
          ))}
        </div>
      )}
    </div>
  );
}

type Toast = { id: number; kind: "ok" | "err"; text: string };
const ToastCtx = createContext<(kind: "ok" | "err", text: string) => void>(() => {});
export const useToast = () => useContext(ToastCtx);
export function ToastHost({ children }: { children: ReactNode }) {
  const [list, setList] = useState<Toast[]>([]);
  const push = useCallback((kind: "ok" | "err", text: string) => {
    const id = Date.now() + Math.random();
    setList((l) => [...l.slice(-3), { id, kind, text }]);
    setTimeout(() => setList((l) => l.filter((t) => t.id !== id)), kind === "err" ? 7000 : 2800);
  }, []);
  return (
    <ToastCtx.Provider value={push}>
      {children}
      <div className="fixed bottom-4 right-4 z-[60] flex w-[360px] flex-col gap-2">
        {list.map((t) => (
          <div key={t.id} className="card pop flex items-start gap-2 px-3 py-2.5">
            {t.kind === "ok" ? <CheckCircle2 size={16} className="mt-0.5 shrink-0 text-ok" /> : <AlertTriangle size={16} className="mt-0.5 shrink-0 text-danger" />}
            <div className="select-text break-words text-[12.5px]">{t.text}</div>
          </div>
        ))}
      </div>
    </ToastCtx.Provider>
  );
}

export function Field({ label, children, hint }: { label: string; children: ReactNode; hint?: string }) {
  return <label className="block"><div className="mb-1 text-[12px] font-medium text-muted">{label}</div>{children}{hint && <div className="mt-1 text-[11px] text-muted">{hint}</div>}</label>;
}

export const fmtBytes = (n: number | null | undefined) => {
  if (n == null) return "";
  const u = ["B", "KB", "MB", "GB", "TB"]; let i = 0; let v = n;
  while (v >= 1024 && i < u.length - 1) { v /= 1024; i++; }
  return `${v.toFixed(v >= 10 || i === 0 ? 0 : 1)} ${u[i]}`;
};
