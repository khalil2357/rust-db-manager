import { useEffect, useRef } from "react";

/** Tiny command bus so the menu bar / toolbar can drive whichever view is active. */
export type Cmd = "new-connection" | "back" | "disconnect" | "refresh" | "toggle-theme" | "new-query" | "execute" | "rescan" | "close-tab" | "about";
export const cmd = (name: Cmd) => window.dispatchEvent(new CustomEvent("dbdeck:cmd", { detail: name }));
export function useCmd(handler: (c: Cmd) => void) {
  const h = useRef(handler);
  h.current = handler;
  useEffect(() => {
    const f = (e: Event) => h.current((e as CustomEvent<Cmd>).detail);
    window.addEventListener("dbdeck:cmd", f);
    return () => window.removeEventListener("dbdeck:cmd", f);
  }, []);
}
/** Cursor position for the status bar. */
export const setPos = (ln: number, col: number) => window.dispatchEvent(new CustomEvent("dbdeck:pos", { detail: { ln, col } }));
