import { createSignal, onSettled, type ParentComponent, Show } from 'solid-js';
import { type Draft, draftProblem } from '../core/email';

type ComposeFormProps = {
  /** True while a message is on its way to Gmail. */
  sending: boolean;
  /** Why the last send failed, if it did. */
  failure: string | null;
  /** Send the draft. Resolves `true` when Gmail accepted it. */
  onSubmit: (draft: Draft) => Promise<boolean>;
  /**
   * What the form starts with: a reply or forward, already addressed. Its
   * `inReplyTo` and `original` go with what is sent. Empty when not given.
   */
  initial?: Draft;
  /** Which field takes focus when the form appears; none when not given. */
  focus?: 'to' | 'body';
  /** Close the form without sending. Shows a Discard button when given. */
  onCancel?: () => void;
};

const fieldClass =
  'w-full rounded-md border border-slate-300 bg-transparent px-3 py-2 outline-none placeholder:text-slate-400 focus:border-sky-600 focus:ring-2 focus:ring-sky-600/20 dark:border-slate-700';

/**
 * The form for writing a message. It keeps the typed text; the host sends.
 * Its children, such as the message being answered, show below the text.
 */
export const ComposeForm: ParentComponent<ComposeFormProps> = (props) => {
  const [to, setTo] = createSignal(() => props.initial?.to ?? '');
  const [subject, setSubject] = createSignal(
    () => props.initial?.subject ?? ''
  );
  const [body, setBody] = createSignal(() => props.initial?.body ?? '');
  const [problem, setProblem] = createSignal<string | null>(null);
  let toField: HTMLInputElement | undefined;
  let bodyField: HTMLTextAreaElement | undefined;

  // An answer starts where Gmail starts it: in the text of a reply, or in
  // the recipients of a forward.
  onSettled(() => {
    if (props.focus === 'to') {
      toField?.focus();
    } else if (props.focus === 'body') {
      bodyField?.focus();
    }
  });

  const submit = async (event: SubmitEvent) => {
    event.preventDefault();

    const draft: Draft = {
      to: to(),
      subject: subject(),
      body: body(),
      inReplyTo: props.initial?.inReplyTo,
      original: props.initial?.original,
    };
    const found = draftProblem(draft);
    setProblem(found);

    if (found !== null) {
      return;
    }

    // Keep the text when sending fails so the person can fix it and retry.
    const sent = await props.onSubmit(draft);

    if (sent) {
      setTo('');
      setSubject('');
      setBody('');
    }
  };

  return (
    <form
      onSubmit={submit}
      class="rounded-xl border border-slate-200 bg-white p-4 shadow-sm dark:border-slate-800 dark:bg-slate-900"
    >
      <label class="block">
        <span class="text-sm text-slate-600 dark:text-slate-400">To</span>
        <input
          ref={(element) => (toField = element)}
          name="to"
          value={to()}
          onInput={(event) => setTo(event.currentTarget.value)}
          placeholder="name@example.com, another@example.com"
          autocomplete="off"
          inputmode="email"
          class={['mt-1', fieldClass]}
        />
      </label>

      <label class="mt-3 block">
        <span class="text-sm text-slate-600 dark:text-slate-400">Subject</span>
        <input
          name="subject"
          value={subject()}
          onInput={(event) => setSubject(event.currentTarget.value)}
          autocomplete="off"
          class={['mt-1', fieldClass]}
        />
      </label>

      <label class="mt-3 block">
        <span class="text-sm text-slate-600 dark:text-slate-400">Message</span>
        <textarea
          ref={(element) => (bodyField = element)}
          name="body"
          value={body()}
          onInput={(event) => setBody(event.currentTarget.value)}
          rows="10"
          class={['mt-1 resize-y', fieldClass]}
        />
      </label>

      {props.children}

      <div class="mt-3 flex items-center justify-between gap-4">
        <p role="alert" class="text-sm text-red-700 dark:text-red-400">
          {problem() ?? props.failure}
        </p>

        <div class="flex shrink-0 items-center gap-2">
          <Show when={props.onCancel}>
            {(cancel) => (
              <button
                type="button"
                onClick={() => cancel()()}
                disabled={props.sending}
                class="rounded-md px-4 py-2 text-sm font-medium text-slate-700 hover:bg-slate-100 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700 disabled:opacity-60 dark:text-slate-300 dark:hover:bg-slate-800"
              >
                Discard
              </button>
            )}
          </Show>

          <button
            type="submit"
            disabled={props.sending}
            class="rounded-md bg-sky-700 px-4 py-2 text-sm font-medium text-white hover:bg-sky-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700 disabled:opacity-60"
          >
            {props.sending ? 'Sending…' : 'Send'}
          </button>
        </div>
      </div>
    </form>
  );
};
