// Hold Space, or hold the button. Whatever happens to the page meanwhile, a hold always ends.

import { useEffect, useRef, useState, type PointerEvent } from "react";
import type { Dictation } from "./dictation";

const TYPES = "textarea, select, [contenteditable], input:not([type=radio], [type=checkbox], [type=button], [type=submit])";
const PRESSES = "button, input, summary, a[href]";
/** In a window's own text box a short press types a space, and a long one talks. */
const LONG_MS = 340;
/** Letting go this far away from the button throws the recording away. */
const AWAY_PX = 72;

export function useSpace(d: Dictation) {
  useEffect(() => {
    let down = false;
    let long: ReturnType<typeof setTimeout> | undefined;
    let pointed = false;
    /** The control that has the focus because somebody clicked it. Space talks there. With Tab it presses it. */
    let clicked: Element | null = null;

    const begin = () => {
      if (d.free) d.finish();
      else d.start("hold");
    };
    const end = () => {
      clearTimeout(long);
      if (!down) return;
      down = false;
      d.release();
    };
    const onDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape" && d.busy) {
        ev.preventDefault();
        return d.cancel();
      }
      if (ev.code !== "Space") return clearTimeout(long);
      if (down) return ev.preventDefault();
      if (ev.repeat || ev.isComposing || ev.ctrlKey || ev.altKey || ev.metaKey || ev.shiftKey) return;
      const at = ev.target instanceof Element ? ev.target : document.body;
      const field = at.closest(TYPES);
      if (field) {
        if (!(field instanceof HTMLTextAreaElement) || !field.dataset.app) return;
        const app = field.dataset.app as "chat" | "email" | "notes";
        const { value, selectionStart, selectionEnd } = field;
        clearTimeout(long);
        long = setTimeout(() => {
          if (document.activeElement !== field) return;
          down = true;
          d.edit(app, value, [selectionStart, selectionEnd]);
          begin();
        }, LONG_MS);
        return;
      }
      const control = at.closest(PRESSES);
      if (control && control !== clicked && !control.hasAttribute("data-talk")) return;
      ev.preventDefault();
      down = true;
      begin();
    };
    const onUp = (ev: KeyboardEvent) => {
      if (ev.code !== "Space") return;
      // Or the button that has the focus would be pressed as well.
      if (down) ev.preventDefault();
      end();
    };
    const onPointer = () => {
      pointed = true;
      setTimeout(() => (pointed = false));
      clearTimeout(long);
    };
    const onFocus = (ev: FocusEvent) => {
      clicked = pointed && ev.target instanceof Element ? ev.target : null;
    };
    const onHide = () => document.hidden && end();
    window.addEventListener("keydown", onDown);
    window.addEventListener("keyup", onUp);
    window.addEventListener("blur", end);
    window.addEventListener("pagehide", end);
    window.addEventListener("mousedown", onPointer, true);
    window.addEventListener("focusin", onFocus);
    document.addEventListener("visibilitychange", onHide);
    return () => {
      end();
      window.removeEventListener("keydown", onDown);
      window.removeEventListener("keyup", onUp);
      window.removeEventListener("blur", end);
      window.removeEventListener("pagehide", end);
      window.removeEventListener("mousedown", onPointer, true);
      window.removeEventListener("focusin", onFocus);
      document.removeEventListener("visibilitychange", onHide);
    };
  }, [d]);
}

export function useHoldButton(d: Dictation) {
  const pointer = useRef<number | null>(null);
  const [held, setHeld] = useState(false);
  const [away, setAway] = useState(false);

  const isAway = (ev: PointerEvent<HTMLElement>) => {
    const box = ev.currentTarget.getBoundingClientRect();
    return ev.clientX < box.left - AWAY_PX || ev.clientX > box.right + AWAY_PX || ev.clientY < box.top - AWAY_PX || ev.clientY > box.bottom + AWAY_PX;
  };
  const end = (cancel: boolean) => {
    if (pointer.current === null) return;
    pointer.current = null;
    setHeld(false);
    setAway(false);
    if (cancel) d.cancel();
    else d.release();
  };
  useEffect(() => {
    const over = () => end(false);
    const hide = () => document.hidden && over();
    window.addEventListener("blur", over);
    document.addEventListener("visibilitychange", hide);
    return () => {
      window.removeEventListener("blur", over);
      document.removeEventListener("visibilitychange", hide);
    };
  });

  return {
    held,
    away,
    handlers: {
      onPointerDown: (ev: PointerEvent<HTMLElement>) => {
        if (ev.button !== 0 || !ev.isPrimary || pointer.current !== null) return;
        if (d.free) return d.finish();
        ev.currentTarget.setPointerCapture(ev.pointerId);
        pointer.current = ev.pointerId;
        setHeld(true);
        d.start("hold");
      },
      onPointerMove: (ev: PointerEvent<HTMLElement>) => {
        if (ev.pointerId === pointer.current) setAway(isAway(ev));
      },
      onPointerUp: (ev: PointerEvent<HTMLElement>) => {
        if (ev.pointerId === pointer.current) end(isAway(ev));
      },
      onPointerCancel: (ev: PointerEvent<HTMLElement>) => {
        if (ev.pointerId === pointer.current) end(false);
      },
      onLostPointerCapture: (ev: PointerEvent<HTMLElement>) => {
        if (ev.pointerId === pointer.current) end(false);
      },
      onContextMenu: (ev: { preventDefault(): void }) => ev.preventDefault(),
      // Enter, or a screen reader: press once to start and once more to finish.
      onClick: (ev: { detail: number }) => {
        if (ev.detail !== 0) return;
        if (d.free) d.finish();
        else d.start("handsFree");
      },
    },
  };
}
