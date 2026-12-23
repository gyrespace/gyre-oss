type ReconnectNoticeProps = {
  /** What the person cannot do until they reconnect. */
  message: string;
  /** Where reconnecting happens: the sign-in address, a full navigation. */
  reconnectUrl: string;
};

/** Says that Gmail is not connected and offers the way to connect it. */
export function ReconnectNotice(props: ReconnectNoticeProps) {
  return (
    <p
      role="alert"
      class="rounded-md border border-amber-300 bg-amber-50 px-3 py-2 text-sm text-amber-900 dark:border-amber-800 dark:bg-amber-950 dark:text-amber-200"
    >
      {props.message} {/* `target` opts the link out of the client router. */}
      <a
        href={props.reconnectUrl}
        target="_self"
        class="font-medium underline underline-offset-4"
      >
        Reconnect Gmail
      </a>
    </p>
  );
}
