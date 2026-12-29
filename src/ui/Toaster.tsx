import { useEffect, useRef } from "react";
import { closeToast, useToasts, type Toast } from "../lib/toast";
import { CloseIcon } from "./Icons";

function Item({ item }: { item: Toast }) {
  const left = useRef(item.ms);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const since = useRef(0);
  const go = () => {
    clearTimeout(timer.current);
    since.current = Date.now();
    timer.current = setTimeout(() => closeToast(item.id), left.current);
  };
  // Reading it should not be a race.
  const hold = () => {
    clearTimeout(timer.current);
    left.current = Math.max(1500, left.current - (Date.now() - since.current));
  };
  useEffect(() => {
    go();
    return () => clearTimeout(timer.current);
  }, []);
  return (
    <li className="toast" onPointerEnter={hold} onPointerLeave={go} onFocus={hold} onBlur={go}>
      <span>{item.text}</span>
      {item.action && (
        <button
          type="button"
          className="toast-act"
          onClick={() => {
            item.action!.run();
            closeToast(item.id);
          }}
        >
          {item.action.label}
        </button>
      )}
      <button type="button" className="toast-x" aria-label="Dismiss" onClick={() => closeToast(item.id)}>
        <CloseIcon />
      </button>
    </li>
  );
}

export function Toaster() {
  const toasts = useToasts();
  return (
    <section className="toaster" aria-label="Messages">
      <div role="status" aria-live="polite">
        <ul>
          {toasts.map((t) => (
            <Item key={t.id} item={t} />
          ))}
        </ul>
      </div>
    </section>
  );
}
