import { useEffect, useRef } from "react";
import { api } from "../lib/api";
import { VoiceLine, type VoiceMode } from "../lib/voice";

const readColors = (el: Element) => {
  const style = getComputedStyle(el);
  return { said: style.getPropertyValue("--line-said").trim(), written: style.getPropertyValue("--line-written").trim(), rest: style.getPropertyValue("--line-rest").trim() };
};

/** The voice line on a page, fed by `level`. */
export function VoiceMeter({ mode, width, height, className = "" }: { mode: VoiceMode; width: number; height: number; className?: string }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const line = useRef<VoiceLine>(undefined);
  useEffect(() => {
    const el = canvas.current!;
    const voice = new VoiceLine(el, readColors(el));
    line.current = voice;
    const theme = () => requestAnimationFrame(() => voice.setColors(readColors(el)));
    window.addEventListener("uttered:theme", theme);
    const off = api.on("level", (level) => voice.push(level));
    return () => {
      off();
      voice.stop();
      window.removeEventListener("uttered:theme", theme);
    };
  }, []);
  useEffect(() => line.current?.resize(width, height), [width, height]);
  useEffect(() => line.current?.set(mode), [mode]);
  return <canvas ref={canvas} className={`voice ${className}`} aria-hidden="true" />;
}
