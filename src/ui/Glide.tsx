import { useLayoutEffect, useRef, useState } from "react";

/**
 * The mark on the chosen item of a list. It slides to the next one instead of jumping there.
 * Goes first in the list. `to` finds the item, and a new `on` says that another one was chosen.
 */
export function Glide({ as: As = "i", to, on }: { as?: "i" | "li"; to: string; on: unknown }) {
  const ref = useRef<HTMLElement>(null);
  useLayoutEffect(() => place(ref.current!, to, true), [to, on]);
  useLayoutEffect(() => {
    // A font arrived, the window changed, or the list was hidden until now: be there, without a journey.
    if (typeof ResizeObserver === "undefined") return;
    const seen = new ResizeObserver(() => ref.current && place(ref.current, to, false));
    seen.observe(ref.current!.parentElement!);
    return () => seen.disconnect();
  }, [to]);
  return <As ref={ref as never} className="glide" aria-hidden="true" role={As === "li" ? "presentation" : undefined} />;
}

function place(mark: HTMLElement, to: string, slide: boolean) {
  const list = mark.parentElement!;
  const item = list.querySelector<HTMLElement>(to);
  const a = item?.getBoundingClientRect();
  if (!a?.width) return mark.removeAttribute("data-on");
  const b = list.getBoundingClientRect();
  if (!slide || !mark.hasAttribute("data-on")) mark.style.transition = "none";
  mark.style.transform = `translate(${a.left - b.left - list.clientLeft + list.scrollLeft}px, ${a.top - b.top - list.clientTop + list.scrollTop}px)`;
  mark.style.width = `${a.width}px`;
  mark.style.height = `${a.height}px`;
  mark.setAttribute("data-on", "");
  if (mark.style.transition) {
    void mark.offsetWidth;
    mark.style.transition = "";
  }
}

/** Which way to slide when `key` changes: 1 onwards in the list, -1 back, and 0 before anything has moved. */
export function useWay(key: string | null, at: number): number {
  const [last, setLast] = useState({ key, at, way: 0 });
  if (last.key === key) return last.way;
  const next = { key, at, way: last.key === null ? 0 : at < last.at ? -1 : 1 };
  setLast(next);
  return next.way;
}
