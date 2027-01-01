import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import type { Side } from "../lib/types";
import { SIDES } from "./words";

const BARS = 26;
const WIDTH = BARS * 4 - 2;
const HEIGHT = 20;

export function useCalm(): boolean {
  const [calm, setCalm] = useState(() => window.matchMedia("(prefers-reduced-motion: reduce)").matches);
  useEffect(() => {
    const media = window.matchMedia("(prefers-reduced-motion: reduce)");
    const read = () => setCalm(media.matches);
    media.addEventListener("change", read);
    return () => media.removeEventListener("change", read);
  }, []);
  return calm;
}

/**
 * The last few seconds of one side. It is drawn when a level arrives, ten times a second, and
 * never in between: a call needs the computer more than this does.
 */
export function Meter({ side, talking, off, note }: { side: Side; talking: boolean; off: boolean; note: string | null }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const calm = useCalm();
  const worded = Boolean(note) || calm;
  useEffect(() => {
    const el = canvas.current;
    const ctx = el?.getContext("2d");
    if (!el || !ctx) return;
    const levels = new Array<number>(BARS).fill(0);
    const draw = () => {
      const scale = Math.max(1, window.devicePixelRatio || 1);
      if (el.width !== Math.round(WIDTH * scale)) {
        el.width = Math.round(WIDTH * scale);
        el.height = Math.round(HEIGHT * scale);
      }
      const style = getComputedStyle(el);
      const said = style.getPropertyValue("--line-said").trim();
      const rest = style.getPropertyValue("--line-rest").trim();
      ctx.setTransform(scale, 0, 0, scale, 0, 0);
      ctx.clearRect(0, 0, WIDTH, HEIGHT);
      levels.forEach((level, i) => {
        // Levels are in decibels underneath, so talking is always near the top. This shows its ups and downs.
        const h = Math.max(2, Math.round(Math.pow(Math.min(1, level), 2.4) * HEIGHT));
        ctx.fillStyle = h > 2 ? said : rest;
        ctx.fillRect(i * 4, (HEIGHT - h) / 2, 2, h);
      });
    };
    draw();
    const stop = api.on("meetingLevel", (level) => {
      if (document.hidden) return;
      levels.push(Number(level[side]) || 0);
      levels.shift();
      draw();
    });
    window.addEventListener("uttered:shade", draw);
    return () => {
      stop();
      window.removeEventListener("uttered:shade", draw);
    };
    // A word takes the place of the picture for a while. Afterwards there is a new one to draw on.
  }, [side, worded]);
  const word = note ?? (off ? "paused" : talking ? "talking" : "quiet");
  return (
    <div className="meter" role="img" aria-label={`${SIDES[side]}: ${word}`} data-off={off || undefined}>
      <span>{SIDES[side]}</span>
      {worded ? (
        <span className="meter-word">{word}</span>
      ) : (
        <span className="meter-view">
          <canvas ref={canvas} style={{ width: WIDTH, height: HEIGHT }} />
        </span>
      )}
    </div>
  );
}
