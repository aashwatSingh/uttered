import { useEffect, useState } from "react";

const LESS_MOTION = "(prefers-reduced-motion: reduce)";

/** True while the system asks for less motion. */
export function useCalm(): boolean {
  const [calm, setCalm] = useState(() => window.matchMedia(LESS_MOTION).matches);
  useEffect(() => {
    const media = window.matchMedia(LESS_MOTION);
    const read = () => setCalm(media.matches);
    media.addEventListener("change", read);
    return () => media.removeEventListener("change", read);
  }, []);
  return calm;
}
