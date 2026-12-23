import { createSignal, flush, Show } from 'solid-js';

type DeleteAccountProps = {
  /** True while the account is being deleted. */
  deleting: boolean;
  /**
   * Delete the account. Resolves to `null` when it is gone, or to a message
   * saying why not.
   */
  onDelete: () => Promise<string | null>;
};

/**
 * The last section of Settings' Account tab: a way to delete the account.
 * The first button only asks; the account goes when the person confirms.
 * Deleting also withdraws Gyre's access in the person's Google account
 * when Gyre still holds it; the signed-out page then says how that went.
 * What deleting removes is in the Privacy Policy, under "Your choices".
 */
export function DeleteAccount(props: DeleteAccountProps) {
  const [confirming, setConfirming] = createSignal(false);
  const [problem, setProblem] = createSignal<string | null>(null);
  let confirmButton: HTMLButtonElement | undefined;
  let askButton: HTMLButtonElement | undefined;

  const ask = () => {
    setProblem(null);
    setConfirming(true);
    // Draw the question now, so its button can take focus.
    flush();
    confirmButton?.focus();
  };

  const cancel = () => {
    setConfirming(false);
    flush();
    askButton?.focus();
  };

  const confirm = async () => {
    setProblem(await props.onDelete());
  };

  return (
    <section
      aria-labelledby="delete-account-heading"
      class="rounded-2xl px-5 py-4"
    >
      <div class="flex items-center justify-between gap-6">
        <h2 id="delete-account-heading" class="text-sm font-medium">
          Delete account
        </h2>

        <Show when={!confirming()}>
          <button
            ref={(el) => {
              askButton = el;
            }}
            type="button"
            onClick={ask}
            class="shrink-0 rounded-full bg-red-100 px-3 py-1.5 text-sm font-medium text-red-700 hover:bg-red-200 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-red-700 dark:bg-red-950/60 dark:text-red-300 dark:hover:bg-red-900/60"
          >
            Delete account
          </button>
        </Show>
      </div>

      <Show when={confirming()}>
        <fieldset class="mt-4 rounded-lg bg-red-50 p-4 dark:bg-red-950/40">
          <legend class="float-left w-full text-sm font-medium">
            Delete your account? This cannot be undone.
          </legend>
          <div class="mt-3 flex clear-both flex-wrap gap-2">
            <button
              ref={(el) => {
                confirmButton = el;
              }}
              type="button"
              onClick={confirm}
              disabled={props.deleting}
              class="rounded-md bg-red-700 px-3 py-1.5 text-sm font-medium text-white hover:bg-red-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-red-700 disabled:opacity-60"
            >
              {props.deleting ? 'Deleting…' : 'Yes, delete my account'}
            </button>
            <button
              type="button"
              onClick={cancel}
              disabled={props.deleting}
              class="rounded-md px-3 py-1.5 text-sm font-medium text-slate-700 hover:bg-white focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700 disabled:opacity-60 dark:text-slate-300 dark:hover:bg-slate-800"
            >
              Cancel
            </button>
          </div>
        </fieldset>
      </Show>

      <Show when={problem()}>
        <p role="alert" class="mt-3 text-sm text-red-700 dark:text-red-400">
          {problem()}
        </p>
      </Show>
    </section>
  );
}
