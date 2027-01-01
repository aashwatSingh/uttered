import { useState } from "react";
import { useApp } from "../lib/store";
import type { MeetingSettings } from "../lib/types";
import { Pick } from "../ui/controls";
import { Confirm } from "../ui/Dialog";
import { Row, Section } from "../ui/Setting";
import { meetingSettings } from "./data";
import { WriterList } from "./Writers";

const KEEP = [
  { value: "0", label: "Do not keep it" },
  { value: "7", label: "7 days" },
  { value: "30", label: "30 days" },
] as const;
const HOURS = [
  { value: "1", label: "1 hour" },
  { value: "2", label: "2 hours" },
  { value: "3", label: "3 hours" },
] as const;

/** The part of Settings about meetings. */
export function MeetingsSection() {
  const { settings, change } = useApp();
  const now = meetingSettings(settings);
  const set = (meetings: Partial<MeetingSettings>) => void change({ meetings });
  const [fewer, setFewer] = useState<MeetingSettings["keepAudioDays"] | null>(null);
  const keep = (days: MeetingSettings["keepAudioDays"]) => (days < now.keepAudioDays ? setFewer(days) : set({ keepAudioDays: days }));
  return (
    <Section id="meetings" title="Meetings" about="Record a meeting from the Notes page. The sound, the transcript and the summary stay on this computer.">
      <Row title="Keep the sound" about="The words are kept either way. An hour takes about 230 MB. If a meeting could not be written down, its sound stays for 7 days, so that you can try again.">
        <Pick label="Keep the sound" value={String(now.keepAudioDays) as "0" | "7" | "30"} options={KEEP} onChange={(days) => keep(Number(days) as MeetingSettings["keepAudioDays"])} />
      </Row>
      <Row title="Longest recording" about="You are asked 5 minutes before the end, and can add one more hour.">
        <Pick label="Longest recording" value={String(now.maxHours) as "1" | "2" | "3"} options={HOURS} onChange={(hours) => set({ maxHours: Number(hours) as MeetingSettings["maxHours"] })} />
      </Row>
      <div className="setting writers">
        <div className="setting-say">
          <h3>Writing model</h3>
          <p className="hint">It writes the summary after a meeting, without the internet. Without one you get the transcript only.</p>
        </div>
      </div>
      <WriterList settings={now} onUse={(writer) => set({ writer })} />
      {fewer !== null && (
        <Confirm
          title="Keep less sound?"
          text={`${fewer ? `The sound of meetings older than ${fewer} days is deleted now.` : "The sound of every meeting that is written down is deleted now. Where that failed, it stays for 7 days."} The words stay. This cannot be undone.`}
          confirm="Delete it"
          onConfirm={() => {
            set({ keepAudioDays: fewer });
            setFewer(null);
          }}
          onClose={() => setFewer(null)}
        />
      )}
    </Section>
  );
}
