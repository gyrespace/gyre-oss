/**
 * Small line icons for the navigation. Decorative: the text beside each one
 * says what it is.
 */

type IconProps = { class?: string };

function Icon(props: IconProps & { d: string }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.75"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
      class={props.class ?? 'size-4'}
    >
      <path d={props.d} />
    </svg>
  );
}

export function MailIcon(props: IconProps) {
  return (
    <Icon
      {...props}
      d="M4 5h16a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1Zm-1 1.5 9 6.5 9-6.5"
    />
  );
}

export function NotesIcon(props: IconProps) {
  return (
    <Icon
      {...props}
      d="M7 3h7l5 5v12a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1Zm7 0v5h5M9 13h6M9 17h4"
    />
  );
}

export function PencilIcon(props: IconProps) {
  return (
    <Icon {...props} d="M4 20h4L19 9a2.8 2.8 0 0 0-4-4L4 16v4Zm9.5-13.5 4 4" />
  );
}

export function SidebarIcon(props: IconProps) {
  return (
    <Icon
      {...props}
      d="M4 4h16a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1Zm5 0v16"
    />
  );
}

export function ReplyIcon(props: IconProps) {
  return (
    <Icon {...props} d="M9 14 4 9l5-5M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5V20" />
  );
}

export function ForwardIcon(props: IconProps) {
  return (
    <Icon {...props} d="m15 14 5-5-5-5M20 9H9.5A5.5 5.5 0 0 0 4 14.5V20" />
  );
}

export function SettingsIcon(props: IconProps) {
  return (
    <Icon
      {...props}
      d="M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Zm7.4-3a7.4 7.4 0 0 0-.1-1.3l2-1.6-2-3.4-2.4 1a7.6 7.6 0 0 0-2.2-1.3L14.4 3h-4l-.4 2.4a7.6 7.6 0 0 0-2.2 1.3l-2.4-1-2 3.4 2 1.6a7.4 7.4 0 0 0 0 2.6l-2 1.6 2 3.4 2.4-1a7.6 7.6 0 0 0 2.2 1.3l.4 2.4h4l.4-2.4a7.6 7.6 0 0 0 2.2-1.3l2.4 1 2-3.4-2-1.6c.1-.4.1-.9.1-1.3Z"
    />
  );
}

export function UserIcon(props: IconProps) {
  return (
    <Icon
      {...props}
      d="M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8Zm-7 8a7 7 0 0 1 14 0"
    />
  );
}

export function ContrastIcon(props: IconProps) {
  return (
    <Icon
      {...props}
      d="M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18Zm0-18v18m0-14a5 5 0 0 1 0 10"
    />
  );
}

export function InfoIcon(props: IconProps) {
  return (
    <Icon {...props} d="M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18Zm0-10v5m0-8h.01" />
  );
}

/** A star: an outline, or solid when `filled`. */
export function StarIcon(props: IconProps & { filled: boolean }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill={props.filled ? 'currentColor' : 'none'}
      stroke="currentColor"
      stroke-width="1.75"
      stroke-linejoin="round"
      aria-hidden="true"
      class={props.class ?? 'size-4.5'}
    >
      <path d="m12 3.5 2.6 5.4 5.9.8-4.3 4.1 1 5.9-5.2-2.8-5.2 2.8 1-5.9L3.5 9.7l5.9-.8Z" />
    </svg>
  );
}

/** A small solid triangle: what it is on opens a menu. */
export function CaretDownIcon(props: IconProps) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="currentColor"
      aria-hidden="true"
      class={props.class ?? 'size-5'}
    >
      <path d="m7 10 5 5 5-5Z" />
    </svg>
  );
}

export function BackIcon(props: IconProps) {
  return <Icon {...props} d="M15 18 9 12l6-6" />;
}

export function SignOutIcon(props: IconProps) {
  return (
    <Icon
      {...props}
      d="M15 4h3a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2h-3M10 17l-5-5 5-5M5 12h11"
    />
  );
}
