import { useId, type ReactNode } from "react";
import { Switch } from "./controls";

/** One part of the settings page. */
export function Section({ id, title, about, children }: { id: string; title: string; about?: ReactNode; children: ReactNode }) {
  return (
    <section className="setting-section" id={`s-${id}`} aria-labelledby={`s-${id}-title`}>
      <h2 id={`s-${id}-title`} tabIndex={-1}>
        {title}
      </h2>
      {about && <p className="hint section-about">{about}</p>}
      <div className="setting-rows">{children}</div>
    </section>
  );
}

interface RowProps {
  title: string;
  about?: ReactNode;
  /** Put the control under the words instead of beside them. */
  tall?: boolean;
  children: ReactNode;
}

export function Row({ title, about, tall, children }: RowProps) {
  return (
    <div className="setting" data-tall={tall || undefined}>
      <div className="setting-say">
        <h3>{title}</h3>
        {about && <p className="hint">{about}</p>}
      </div>
      <div className="setting-do">{children}</div>
    </div>
  );
}

export function Toggle({ title, about, on, disabled, onChange }: { title: string; about?: ReactNode; on: boolean; disabled?: boolean; onChange: (on: boolean) => void }) {
  const id = useId();
  return (
    <div className="setting setting-toggle" data-off={disabled || undefined}>
      <div className="setting-say">
        <h3>{title}</h3>
        {about && (
          <p className="hint" id={id}>
            {about}
          </p>
        )}
      </div>
      <div className="setting-do">
        <Switch on={on} label={title} describedBy={about ? id : undefined} disabled={disabled} onChange={onChange} />
      </div>
    </div>
  );
}
