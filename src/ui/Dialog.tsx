import { useEffect, useId, useRef, type ReactNode } from "react";
import { Button } from "./controls";
import { CloseIcon } from "./Icons";

interface DialogProps {
  title: string;
  onClose: () => void;
  children: ReactNode;
  wide?: boolean;
}

/** A native dialog: the browser keeps focus inside and gives it back on closing. Mark with `data-first` what gets it. */
export function Dialog({ title, onClose, children, wide }: DialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const heading = useId();
  const close = useRef(onClose);
  close.current = onClose;

  useEffect(() => {
    const dialog = ref.current!;
    const opener = document.activeElement;
    if (!dialog.open) dialog.showModal();
    // Not React's autoFocus: that runs before the dialog is open, and the browser then picks Close.
    dialog.querySelector<HTMLElement>("[data-first]")?.focus();
    return () => {
      if (dialog.open) dialog.close();
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus({ preventScroll: true });
    };
  }, []);

  return (
    <dialog
      ref={ref}
      className="dialog"
      data-wide={wide || undefined}
      aria-labelledby={heading}
      onKeyDown={(ev) => {
        // The key that opened it is still down. It must not answer as well.
        if (ev.repeat && ev.key === "Enter" && ev.target instanceof HTMLButtonElement) ev.preventDefault();
      }}
      onCancel={(ev) => {
        ev.preventDefault();
        close.current();
      }}
      onPointerDown={(ev) => {
        if (ev.target === ref.current) close.current();
      }}
    >
      <div className="dialog-in">
        <header>
          <h2 id={heading}>{title}</h2>
          <button type="button" className="icon-btn" aria-label="Close" onClick={() => close.current()}>
            <CloseIcon />
          </button>
        </header>
        {children}
      </div>
    </dialog>
  );
}

interface ConfirmProps {
  title: string;
  text: ReactNode;
  confirm: string;
  cancel?: string;
  busy?: boolean;
  onConfirm: () => void;
  onClose: () => void;
}

export function Confirm({ title, text, confirm, cancel = "Keep it", busy, onConfirm, onClose }: ConfirmProps) {
  return (
    <Dialog title={title} onClose={onClose}>
      <p>{text}</p>
      <div className="dialog-actions">
        <Button data-first onClick={onClose}>
          {cancel}
        </Button>
        <Button look="primary" busy={busy} onClick={onConfirm}>
          {confirm}
        </Button>
      </div>
    </Dialog>
  );
}
