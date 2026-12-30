import { useEffect, useId, useRef, useState } from "react";
import { hrefFor, PAGE_NAMES, PAGES, type Page } from "../lib/route";
import { Glide } from "./Glide";
import { MenuIcon } from "./Icons";
import { ThemeSwitch } from "./ThemeSwitch";

export function Mark({ size = 20 }: { size?: number }) {
  return <img className="mark" src="/mark.svg" width={size} height={size} alt="" />;
}

export function Nav({ page }: { page: Page }) {
  const [open, setOpen] = useState(false);
  const menu = useId();
  const ref = useRef<HTMLElement>(null);
  const button = useRef<HTMLButtonElement>(null);

  useEffect(() => setOpen(false), [page]);

  // Like Amended's bar: out of the way while you read down, back as soon as you go up.
  const [away, setAway] = useState(false);
  // Something of the page is behind the bar, not only the water.
  const [over, setOver] = useState(false);
  useEffect(() => {
    setAway(false);
    let last = window.scrollY;
    setOver(last > 8);
    let raf = 0;
    // Only scrolling by hand counts. A jump to a part of a page leaves the bar where it is.
    let byHand = -1000;
    const hand = (ev: Event) => {
      if (ev instanceof KeyboardEvent && !["ArrowDown", "PageDown", "End", " "].includes(ev.key)) return;
      byHand = performance.now();
    };
    const inputs = ["wheel", "touchmove", "keydown"] as const;
    const read = () => {
      raf = 0;
      const y = window.scrollY;
      setOver(y > 8);
      if (y < 120 || y < last - 8) setAway(false);
      else if (y > last + 8 && performance.now() - byHand < 600 && !ref.current?.contains(document.activeElement)) setAway(true);
      if (Math.abs(y - last) > 8 || y < 120) last = y;
    };
    const queue = () => (raf ||= requestAnimationFrame(read));
    window.addEventListener("scroll", queue, { passive: true });
    inputs.forEach((type) => window.addEventListener(type, hand, { passive: true, capture: true }));
    return () => {
      cancelAnimationFrame(raf);
      inputs.forEach((type) => window.removeEventListener(type, hand, { capture: true }));
      window.removeEventListener("scroll", queue);
    };
  }, [page]);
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

  // Things that stick below the bar can use its room while it is gone.
  const gone = away && !open;
  useEffect(() => {
    document.documentElement.toggleAttribute("data-nav-away", gone);
    return () => document.documentElement.removeAttribute("data-nav-away");
  }, [gone]);

  return (
    <header className="nav" ref={ref} data-away={gone || undefined} data-over={over || undefined} onFocus={() => setAway(false)}>
      <nav aria-label="Pages" data-open={open || undefined}>
        <a className="wordmark" href={hrefFor("home")} tabIndex={page === "home" ? -1 : undefined}>
          <Mark />
          <span>Uttered</span>
        </a>
        <button ref={button} type="button" className="nav-menu" aria-expanded={open} aria-controls={menu} onClick={() => setOpen(!open)}>
          {PAGE_NAMES[page]}
          <MenuIcon />
        </button>
        <ul id={menu}>
          <Glide as="li" to="[aria-current]" on={page} />
          {PAGES.map((p) => (
            <li key={p}>
              <a className="nav-link" href={hrefFor(p)} aria-current={p === page ? "page" : undefined} onClick={() => setOpen(false)}>
                {PAGE_NAMES[p]}
              </a>
            </li>
          ))}
        </ul>
        <ThemeSwitch />
      </nav>
    </header>
  );
}
