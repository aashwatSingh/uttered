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
