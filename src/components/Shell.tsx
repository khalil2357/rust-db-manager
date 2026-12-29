import { useEffect, useRef, useState, type ReactNode } from "react";
import { cmd, useCmd, type Cmd } from "../cmd";
import { Modal } from "./ui";

type Item = { label: string; keys?: string; run: () => void } | "sep";
const exec = (c: string) => () => document.execCommand(c);

const MENUS: [string, Item[]][] = [
  ["File", [{ label: "New Connection…", keys: "⌘N", run: () => cmd("new-connection") }, { label: "Connections", run: () => cmd("back") }, { label: "Disconnect", run: () => cmd("disconnect") }]],
  ["Edit", [{ label: "Undo", keys: "⌘Z", run: exec("undo") }, { label: "Redo", keys: "⇧⌘Z", run: exec("redo") }, "sep", { label: "Cut", keys: "⌘X", run: exec("cut") }, { label: "Copy", keys: "⌘C", run: exec("copy") }, "sep", { label: "Select All", keys: "⌘A", run: exec("selectAll") }]],
  ["View", [{ label: "Refresh", keys: "⌘R", run: () => cmd("refresh") }, { label: "Toggle Dark / Light", run: () => cmd("toggle-theme") }]],
  ["Query", [{ label: "New Query", keys: "⌘T", run: () => cmd("new-query") }, { label: "Execute", keys: "⌘↵", run: () => cmd("execute") }]],
  ["Tools", [{ label: "Rescan Local Servers", run: () => cmd("rescan") }]],
  ["Window", [{ label: "Close Tab", keys: "⌘W", run: () => cmd("close-tab") }]],
  ["Help", [{ label: "About Rust DB Manager", run: () => cmd("about") }]],
];

export default function Shell({ title, children, status, onTheme }: { title: string; children: ReactNode; status?: ReactNode; onTheme: () => void }) {
  const [open, setOpen] = useState<number | null>(null);
  const [about, setAbout] = useState(false);
  const [pos, setPosState] = useState({ ln: 1, col: 1 });
  const bar = useRef<HTMLDivElement>(null);
  useCmd((c: Cmd) => { if (c === "toggle-theme") onTheme(); if (c === "about") setAbout(true); });
  useEffect(() => {
    const h = (e: MouseEvent) => { if (!bar.current?.contains(e.target as Node)) setOpen(null); };
    const p = (e: Event) => setPosState((e as CustomEvent).detail);
    const k = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey)) return;
      const m: Record<string, Cmd> = { n: "new-connection", t: "new-query", r: "refresh", w: "close-tab" };
      if (m[e.key]) { e.preventDefault(); cmd(m[e.key]); }
      if (e.key === "Enter") cmd("execute");
    };
    window.addEventListener("mousedown", h); window.addEventListener("dbdeck:pos", p); window.addEventListener("keydown", k);
    return () => { window.removeEventListener("mousedown", h); window.removeEventListener("dbdeck:pos", p); window.removeEventListener("keydown", k); };
  }, []);
  return (
    <div className="flex h-full flex-col">
      <div ref={bar} className="menubar flex items-center border-b border-line bg-bg px-1" onMouseLeave={() => {}}>
        {MENUS.map(([name, items], i) => (
          <div key={name} className="relative">
            <button className={`px-2.5 py-[3px] ${open === i ? "bg-[var(--sel)]" : "hover:bg-[var(--sel)]"}`} onClick={() => setOpen(open === i ? null : i)} onMouseEnter={() => open !== null && setOpen(i)}>{name}</button>
            {open === i && (
              <div className="absolute left-0 top-full z-50 min-w-[210px] border border-line bg-panel py-0.5">
                {items.map((it, j) => it === "sep" ? <div key={j} className="my-0.5 h-px bg-line" /> : (
                  <button key={j} className="flex w-full justify-between gap-6 px-6 py-[3px] text-left hover:bg-[var(--sel)]" onClick={() => { setOpen(null); it.run(); }}><span>{it.label}</span><span className="text-muted">{it.keys}</span></button>
                ))}
              </div>
            )}
          </div>
        ))}
        <div className="flex-1 text-center text-muted">{title}</div>
      </div>
      <div className="min-h-0 flex-1">{children}</div>
      <div className="statusbar flex h-[22px] shrink-0 items-center gap-6 px-3 text-white">
        <span className="w-24">Ready</span>
        <span className="flex flex-1 items-center gap-6 truncate">{status}</span>
        <span className="w-16">Ln {pos.ln}</span><span className="w-16">Col {pos.col}</span><span>INS</span>
      </div>
      {about && <Modal title="About Rust DB Manager" onClose={() => setAbout(false)} width={380}><div className="space-y-1"><div className="text-[14px] font-semibold">Rust DB Manager 0.0.1</div><div>Native database manager (Rust + Tauri 2).</div><div className="text-muted">github.com/khalil2357/rust-db-manager · MIT</div></div></Modal>}
    </div>
  );
}
