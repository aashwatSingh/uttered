import { useEffect, useId, useRef, useState } from "react";
import { hrefFor, PAGE_NAMES, PAGES, type Page } from "../lib/route";
import { MenuIcon } from "./Icons";

export function Mark({ size = 20 }: { size?: number }) {
  return <img className="mark" src="/mark.svg" width={size} height={size} alt="" />;
}

export function Nav({ page }: { page: Page }) {
  const [open, setOpen] = useState(false);
  const menu = useId();
  const ref = useRef<HTMLElement>(null);
  const button = useRef<HTMLButtonElement>(null);

  useEffect(() => setOpen(false), [page]);
  useEffect(() => {
    if (!open) return;
    const away = (ev: Event) => {
      if (!ref.current?.contains(ev.target as Node)) setOpen(false);
    };
    const key = (ev: KeyboardEvent) => {
      if (ev.key !== "Escape") return;
      setOpen(false);
      button.current?.focus();
    };
    document.addEventListener("pointerdown", away);
    document.addEventListener("focusin", away);
    document.addEventListener("keydown", key);
    return () => {
      document.removeEventListener("pointerdown", away);
      document.removeEventListener("focusin", away);
      document.removeEventListener("keydown", key);
    };
  }, [open]);

  return (
    <header className="nav" ref={ref}>
      <nav aria-label="Pages" data-open={open || undefined}>
        <a className="wordmark" href={hrefFor("home")} aria-label="Uttered, home" tabIndex={page === "home" ? -1 : undefined}>
          <Mark />
          <span>Uttered</span>
        </a>
        <button ref={button} type="button" className="nav-menu" aria-expanded={open} aria-controls={menu} onClick={() => setOpen(!open)}>
          {PAGE_NAMES[page]}
          <MenuIcon />
        </button>
        <ul id={menu}>
          {PAGES.map((p) => (
            <li key={p}>
              <a className="nav-link" href={hrefFor(p)} aria-current={p === page ? "page" : undefined} onClick={() => setOpen(false)}>
                {PAGE_NAMES[p]}
              </a>
            </li>
          ))}
        </ul>
      </nav>
    </header>
  );
}
