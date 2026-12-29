import { useEffect, useRef, useState } from "react";
import { startWater, type WaterStats } from "../lib/water";

declare global {
  interface Window {
    __water?: WaterStats;
  }
}

export function Water({ deep }: { deep: boolean }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const [live, setLive] = useState(false);
  useEffect(() => {
    const water = ref.current && startWater(ref.current);
    if (!water) return;
    window.__water = water.stats;
    const timer = setTimeout(() => setLive(true), 30);
    return () => {
      clearTimeout(timer);
      water.stop();
    };
  }, []);
  return <canvas ref={ref} className="water" data-live={live || undefined} data-deep={deep || undefined} aria-hidden="true" />;
}
