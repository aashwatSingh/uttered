import type { SVGProps } from "react";

const Icon = ({ children, ...rest }: SVGProps<SVGSVGElement>) => (
  <svg viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false" {...rest}>
    {children}
  </svg>
);

export const CloseIcon = () => (
  <Icon>
    <path d="M4 4l8 8M12 4l-8 8" />
  </Icon>
);
export const CheckIcon = () => (
  <Icon>
    <path d="M3 8.6l3.3 3.2L13 4.6" />
  </Icon>
);
export const StopIcon = () => (
  <Icon>
    <rect x="4.25" y="4.25" width="7.5" height="7.5" rx="1.5" fill="currentColor" stroke="none" />
  </Icon>
);
export const MicIcon = () => (
  <Icon>
    <rect x="5.75" y="1.75" width="4.5" height="7.5" rx="2.25" />
    <path d="M3.25 7.5a4.75 4.75 0 0 0 9.5 0M8 12.25v2" />
  </Icon>
);
export const SearchIcon = () => (
  <Icon>
    <circle cx="7" cy="7" r="4.25" />
    <path d="M10.2 10.2L14 14" />
  </Icon>
);
export const PinIcon = ({ on }: { on: boolean }) => (
  <Icon fill={on ? "currentColor" : "none"}>
    <path d="M5.25 2h5.5l-.75 4.25L12 8.5H4l2-2.25zM8 8.5V14" />
  </Icon>
);
export const StarIcon = ({ on }: { on: boolean }) => (
  <Icon fill={on ? "currentColor" : "none"} strokeWidth="1.3">
    <path d="M8 1.9l1.85 3.85 4.2.55-3.1 2.9.8 4.2L8 11.35 4.25 13.4l.8-4.2-3.1-2.9 4.2-.55z" />
  </Icon>
);
export const MenuIcon = () => (
  <Icon>
    <path d="M4.5 6.5L8 10l3.5-3.5" />
  </Icon>
);
export const BackIcon = () => (
  <Icon>
    <path d="M9.5 3.5L5 8l4.5 4.5" />
  </Icon>
);
export const PlusIcon = () => (
  <Icon>
    <path d="M8 3v10M3 8h10" />
  </Icon>
);
export const SunIcon = () => (
  <Icon className="theme-sun">
    <circle cx="8" cy="8" r="2.7" fill="currentColor" stroke="none" />
    <path d="M8 1.6v1.5M8 12.9v1.5M1.6 8h1.5M12.9 8h1.5M3.5 3.5l1 1M11.5 11.5l1 1M12.5 3.5l-1 1M4.5 11.5l-1 1" />
  </Icon>
);
export const MoonIcon = () => (
  <Icon className="theme-moon">
    <path d="M13.4 9.6A5.8 5.8 0 1 1 6.4 2.6a4.7 4.7 0 0 0 7 7z" fill="currentColor" stroke="none" />
  </Icon>
);
export const PauseIcon = () => (
  <Icon>
    <path d="M5.75 4.25v7.5M10.25 4.25v7.5" strokeWidth="2" />
  </Icon>
);
/** Two people talking: a meeting. */
export const MeetingIcon = () => (
  <Icon>
    <path d="M6.9 9.6H4.6L2.2 11.4V4.2A1.4 1.4 0 0 1 3.6 2.8h5.2a1.4 1.4 0 0 1 1.4 1.4v1" />
    <path d="M7.4 8.1a1.2 1.2 0 0 1 1.2-1.2h4a1.2 1.2 0 0 1 1.2 1.2v5.4l-2-1.6H8.6a1.2 1.2 0 0 1-1.2-1.2z" />
  </Icon>
);
export const EditIcon = () => (
  <Icon>
    <path d="M3 13l.7-3L10.8 2.9a1.2 1.2 0 0 1 1.7 0l.6.6a1.2 1.2 0 0 1 0 1.7L6 12.3z" />
  </Icon>
);
export const DownIcon = () => (
  <Icon>
    <path d="M8 3v10M4 9l4 4 4-4" />
  </Icon>
);
export const TrashIcon = () => (
  <Icon>
    <path d="M3 4.5h10M6.25 4.5V3h3.5v1.5M4.25 4.5l.6 8.5h6.3l.6-8.5M6.75 7v3.75M9.25 7v3.75" />
  </Icon>
);
