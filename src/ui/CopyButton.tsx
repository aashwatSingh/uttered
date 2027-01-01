import { useEffect, useRef, useState, type ReactNode } from "react";
import { errorMessage } from "../lib/api";
import { toast } from "../lib/toast";
import { Button } from "./controls";

/** Says "Copied" in its own place for a moment, without changing its size. */
export function CopyButton({ copy, look, children }: { copy: () => Promise<unknown>; look?: "plain" | "primary" | "quiet"; children: ReactNode }) {
  const [done, setDone] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const run = async () => {
    try {
      await copy();
      setDone(true);
      clearTimeout(timer.current);
      timer.current = setTimeout(() => setDone(false), 2200);
    } catch (error) {
      toast({ text: errorMessage(error), tone: "problem" });
    }
  };
  return (
    <>
      <Button small look={look} className="copy" onClick={() => void run()}>
        <span data-off={done || undefined}>{children}</span>
        <span data-off={!done || undefined} aria-hidden={!done}>
          Copied
        </span>
      </Button>
      <span className="sr" role="status">
        {done ? "Copied" : ""}
      </span>
    </>
  );
}
