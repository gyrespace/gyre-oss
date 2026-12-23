import { Show } from 'solid-js';
import { type Email, type OpenedEmail, senderLine } from '../core/email';
import { EmailFrame } from './email-frame';
import { EmailText } from './email-text';

const receivedAtFormat = new Intl.DateTimeFormat(undefined, {
  dateStyle: 'full',
  timeStyle: 'short',
});

type EmailHeadingProps = {
  /** What is known about the email: from the list, or from Gmail. */
  email: Pick<Email, 'senderName' | 'senderAddress' | 'receivedAt'>;
};

/**
 * Who a message is from and when. Everything here is in the list. The
 * conversation's subject is the page's heading, said once above its
 * messages.
 */
export function EmailHeading(props: EmailHeadingProps) {
  return (
    <>
      <dl class="grid grid-cols-[3rem_1fr] gap-x-3 gap-y-1 text-sm">
        <dt class="text-slate-500 dark:text-slate-400">From</dt>
        <dd class="break-words">{senderLine(props.email)}</dd>

        <dt class="text-slate-500 dark:text-slate-400">Date</dt>
        <dd>
          <time datetime={props.email.receivedAt.toISOString()}>
            {receivedAtFormat.format(props.email.receivedAt)}
          </time>
        </dd>
      </dl>
    </>
  );
}

type EmailDetailsProps = {
  /** The email as Gmail returned it. */
  email: OpenedEmail;
};

/**
 * What only Gmail knows: who the message was to, and its text when it has
 * no HTML version. A message with an HTML version marks itself so the frame
 * beside this, already loading, is shown.
 */
export function EmailDetails(props: EmailDetailsProps) {
  return (
    <>
      <dl class="mt-1 grid grid-cols-[3rem_1fr] gap-x-3 text-sm">
        <dt class="text-slate-500 dark:text-slate-400">To</dt>
        <dd class="break-words">{props.email.to || '(not shown)'}</dd>
      </dl>

      <hr class="my-4 border-slate-200 dark:border-slate-800" />

      <Show
        when={props.email.hasHtml}
        fallback={<EmailText body={props.email.body} />}
      >
        {/* Shows the frame that sits after this; see `EmailFrameSlot`. */}
        <span data-show-frame hidden />
      </Show>
    </>
  );
}

type EmailFrameSlotProps = {
  /** The address of the page that shows the email's HTML version. */
  src: string;
};

/**
 * The frame for the email's HTML version, placed in the page from the
 * start so its page loads at the same time as the email's details,
 * instead of after them. It stays out of sight, and out of the way, until
 * the details say there is an HTML version to show (`EmailDetails` marks
 * that, and the enclosing `group` reveals the frame). For an email without
 * one, it never appears.
 */
export function EmailFrameSlot(props: EmailFrameSlotProps) {
  return (
    <div class="pointer-events-none invisible absolute inset-x-0 top-0 group-has-[[data-show-frame]]:pointer-events-auto group-has-[[data-show-frame]]:visible group-has-[[data-show-frame]]:static">
      <EmailFrame src={props.src} />
    </div>
  );
}
