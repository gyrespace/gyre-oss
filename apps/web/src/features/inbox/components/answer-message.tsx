import { ForwardIcon, ReplyIcon } from '@app/components/app/icons';
import {
  createMemo,
  createSignal,
  isPending,
  Loading,
  Match,
  Show,
  Switch,
  useContext,
} from 'solid-js';
import { InboxContext } from '../context/inbox-context';
import {
  type AnswerKind,
  answerDraft,
  type Draft,
  MailboxDisconnectedError,
  type OpenedEmail,
  senderLine,
} from '../core/email';
import { createCompose } from '../primitives/create-compose';
import { ComposeForm } from './compose-form';
import { EmailFrame } from './email-frame';
import { EmailText } from './email-text';
import { ReconnectNotice } from './reconnect-notice';

type AnswerMessageProps = {
  /** The message answered: the newest of the conversation, as in Gmail. */
  id: string;
  /** The signed-in person's address, so a reply to their own message goes to its recipients. */
  selfAddress: string | null;
  /** Where reconnecting Gmail happens: the sign-in address. */
  reconnectUrl: string;
  /** Called once Gmail has accepted an answer. */
  onSent?: () => void;
};

/** What the answer form starts from, once the original is fetched. */
type Prepared =
  | { readonly kind: 'closed' }
  | {
      readonly kind: 'ready';
      readonly answer: AnswerKind;
      readonly draft: Draft;
      readonly original: OpenedEmail;
    }
  | { readonly kind: 'disconnected' }
  | { readonly kind: 'failed'; readonly message: string };

const NAMES: Record<AnswerKind, string> = {
  reply: 'Reply',
  forward: 'Forward',
};

const buttonClass =
  'inline-flex items-center gap-2 rounded-full border border-slate-300 px-5 py-2 text-sm font-medium text-slate-700 hover:bg-slate-100 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700 disabled:opacity-60 dark:border-slate-700 dark:text-slate-300 dark:hover:bg-slate-800';

/**
 * Reply and Forward, below a conversation, the way Gmail offers them.
 *
 * Choosing one fetches the message's text from Gmail and opens a form
 * already filled in: a reply addressed to the sender and quoting them, a
 * forward carrying the whole message. Everything in it can be changed
 * before sending. What is sent joins the conversation.
 */
export function AnswerMessage(props: AnswerMessageProps) {
  const source = useContext(InboxContext);
  const compose = createCompose(source);
  // A new object on every choice, so choosing again after a failure
  // fetches again.
  const [chosen, setChosen] = createSignal<{
    readonly answer: AnswerKind;
  } | null>(null);
  // Whether the last answer was sent, until another is started.
  const [sent, setSent] = createSignal(false);

  const prepared = createMemo(async (): Promise<Prepared> => {
    const choice = chosen();
    const id = props.id;
    const self = props.selfAddress;

    if (choice === null) {
      return { kind: 'closed' };
    }

    const answer = choice.answer;

    try {
      const original = await source.open(id);
      return {
        kind: 'ready',
        answer,
        draft: answerDraft(answer, original, self),
        original,
      };
    } catch (error) {
      if (error instanceof MailboxDisconnectedError) {
        return { kind: 'disconnected' };
      }
      return {
        kind: 'failed',
        message:
          error instanceof Error ? error.message : 'Something went wrong.',
      };
    }
  });

  const choose = (answer: AnswerKind) => {
    setSent(false);
    setChosen({ answer });
  };

  const send = async (draft: Draft) => {
    const accepted = await compose.send(draft);
    if (accepted) {
      setSent(true);
      setChosen(null);
      props.onSent?.();
    }
    return accepted;
  };

  const ready = () => {
    const state = prepared();
    return state.kind === 'ready' && state;
  };

  const problem = () => {
    const state = prepared();
    return state.kind === 'failed' ? state.message : null;
  };

  // True while the original is being fetched for a new choice.
  const preparing = () => isPending(() => prepared());

  const sendFailure = () => {
    const outcome = compose.outcome();
    return outcome?.kind === 'failed' ? outcome.message : null;
  };

  const buttons = () => (
    <div class="flex flex-wrap items-center gap-3">
      <button
        type="button"
        onClick={() => choose('reply')}
        disabled={preparing()}
        class={buttonClass}
      >
        <ReplyIcon />
        Reply
      </button>
      <button
        type="button"
        onClick={() => choose('forward')}
        disabled={preparing()}
        class={buttonClass}
      >
        <ForwardIcon />
        Forward
      </button>
      <Show when={preparing()}>
        <span class="text-sm text-slate-500 dark:text-slate-400">
          Fetching the message from Gmail…
        </span>
      </Show>
    </div>
  );

  return (
    <div class="mt-2 flex flex-col gap-3">
      <Show when={sent()}>
        <p
          role="status"
          class="rounded-md border border-emerald-300 bg-emerald-50 px-3 py-2 text-sm text-emerald-900 dark:border-emerald-800 dark:bg-emerald-950 dark:text-emerald-200"
        >
          Message sent.
        </p>
      </Show>

      <Loading>
        <Switch
          fallback={
            <>
              {buttons()}
              <Show when={problem()}>
                {(message) => (
                  <p
                    role="alert"
                    class="text-sm text-red-700 dark:text-red-400"
                  >
                    {message()}
                  </p>
                )}
              </Show>
            </>
          }
        >
          <Match when={ready()}>
            {(state) => (
              <section aria-label={NAMES[state().answer]} class="space-y-3">
                <Show when={compose.outcome()?.kind === 'disconnected'}>
                  <ReconnectNotice
                    message="Gmail is not connected, so this message cannot be sent."
                    reconnectUrl={props.reconnectUrl}
                  />
                </Show>
                <ComposeForm
                  initial={state().draft}
                  focus={state().answer === 'reply' ? 'body' : 'to'}
                  sending={compose.sending()}
                  failure={sendFailure()}
                  onSubmit={send}
                  onCancel={() => setChosen(null)}
                >
                  <Show
                    when={state().answer === 'forward'}
                    fallback={
                      <QuotedOriginal
                        email={state().original}
                        htmlUrl={source.htmlUrl(state().original.id)}
                      />
                    }
                  >
                    <ForwardedOriginal
                      email={state().original}
                      htmlUrl={source.htmlUrl(state().original.id)}
                    />
                  </Show>
                </ComposeForm>
              </section>
            )}
          </Match>

          <Match when={prepared().kind === 'disconnected'}>
            <ReconnectNotice
              message="Gmail is not connected, so this message cannot be answered."
              reconnectUrl={props.reconnectUrl}
            />
          </Match>
        </Switch>
      </Loading>
    </div>
  );
}

const originalDateFormat = new Intl.DateTimeFormat(undefined, {
  dateStyle: 'medium',
  timeStyle: 'short',
});

type OriginalProps = {
  /** The message being answered. */
  email: OpenedEmail;
  /** The address of the page that shows its HTML version. */
  htmlUrl: string;
};

/**
 * The message a forward carries, shown below the text the way the
 * recipient will see it: its HTML version in the same sandboxed frame as
 * when reading, or its text. The server adds it, pictures and attachments
 * included, when the forward is sent; it is not part of what is typed.
 */
function ForwardedOriginal(props: OriginalProps) {
  return (
    <div class="mt-3 rounded-md border border-slate-200 p-3 dark:border-slate-800">
      <dl class="grid grid-cols-[4rem_1fr] gap-x-3 text-sm">
        <dt class="col-span-2 text-slate-500 dark:text-slate-400">
          ---------- Forwarded message ---------
        </dt>
        <dt class="text-slate-500 dark:text-slate-400">From</dt>
        <dd class="break-words">{senderLine(props.email)}</dd>
        <dt class="text-slate-500 dark:text-slate-400">Date</dt>
        <dd>{originalDateFormat.format(props.email.receivedAt)}</dd>
        <dt class="text-slate-500 dark:text-slate-400">Subject</dt>
        <dd class="break-words">{props.email.subject}</dd>
        <dt class="text-slate-500 dark:text-slate-400">To</dt>
        <dd class="break-words">{props.email.to}</dd>
      </dl>

      <div class="mt-3">
        <OriginalContent email={props.email} htmlUrl={props.htmlUrl} />
      </div>

      <p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
        Sent with its pictures and attachments.
      </p>
    </div>
  );
}

/** The message as the recipient will see it: in the sandboxed frame, or as text. */
function OriginalContent(props: OriginalProps) {
  return (
    <Show
      when={props.email.hasHtml}
      fallback={<EmailText body={props.email.body} />}
    >
      <EmailFrame src={props.htmlUrl} />
    </Show>
  );
}

/**
 * The message a reply quotes, folded away under "⋯" as in Gmail. Unfolded,
 * it shows the way the recipient will see it: below an "On …, … wrote:"
 * line, set apart by a rule. The server adds it, with the pictures it
 * shows, when the reply is sent; it is not part of what is typed.
 */
function QuotedOriginal(props: OriginalProps) {
  const [shown, setShown] = createSignal(false);

  return (
    <div class="mt-2">
      <button
        type="button"
        onClick={() => setShown((was) => !was)}
        aria-expanded={shown() ? 'true' : 'false'}
        aria-label={shown() ? 'Hide trimmed content' : 'Show trimmed content'}
        title={shown() ? 'Hide trimmed content' : 'Show trimmed content'}
        class="rounded-full bg-slate-200 px-2.5 text-sm leading-5 font-bold tracking-widest text-slate-600 hover:bg-slate-300 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700 dark:bg-slate-700 dark:text-slate-300 dark:hover:bg-slate-600"
      >
        ⋯
      </button>

      <Show when={shown()}>
        <div class="mt-3">
          <p class="text-sm text-slate-500 dark:text-slate-400">
            On {originalDateFormat.format(props.email.receivedAt)},{' '}
            {senderLine(props.email)} wrote:
          </p>
          <blockquote class="mt-2 border-l-2 border-slate-300 pl-3 dark:border-slate-700">
            <OriginalContent email={props.email} htmlUrl={props.htmlUrl} />
          </blockquote>
          <p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
            Quoted below your reply, with its pictures.
          </p>
        </div>
      </Show>
    </div>
  );
}
