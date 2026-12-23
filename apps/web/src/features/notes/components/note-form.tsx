import { createSignal } from 'solid-js';
import { draftProblem, type NoteDraft } from '../core/note';

type NoteFormProps = {
  /** True while a submitted note is being saved. */
  saving: boolean;
  /** Save the draft. Resolves `true` when it was stored. */
  onSubmit: (draft: NoteDraft) => Promise<boolean>;
};

/** The form for writing a new note. It keeps the typed text; the host saves. */
export function NoteForm(props: NoteFormProps) {
  const [title, setTitle] = createSignal('');
  const [body, setBody] = createSignal('');
  const [problem, setProblem] = createSignal<string | null>(null);

  const submit = async (event: SubmitEvent) => {
    event.preventDefault();

    const draft = { title: title(), body: body() };
    const found = draftProblem(draft);
    setProblem(found);

    if (found !== null) {
      return;
    }

    // Keep the text when saving fails so the user can retry.
    const saved = await props.onSubmit(draft);

    if (saved) {
      setTitle('');
      setBody('');
    }
  };

  return (
    <form
      onSubmit={submit}
      class="rounded-xl border border-slate-200 bg-white p-4 shadow-sm dark:border-slate-800 dark:bg-slate-900"
    >
      <label class="block">
        <span class="sr-only">Title</span>
        <input
          name="title"
          value={title()}
          onInput={(event) => setTitle(event.currentTarget.value)}
          placeholder="Title"
          autocomplete="off"
          aria-invalid={problem() !== null ? 'true' : 'false'}
          class="w-full rounded-md border border-slate-300 bg-transparent px-3 py-2 font-medium outline-none placeholder:font-normal placeholder:text-slate-400 focus:border-sky-600 focus:ring-2 focus:ring-sky-600/20 dark:border-slate-700"
        />
      </label>

      <label class="mt-3 block">
        <span class="sr-only">Note</span>
        <textarea
          name="body"
          value={body()}
          onInput={(event) => setBody(event.currentTarget.value)}
          placeholder="Write a note…"
          rows="3"
          class="w-full resize-y rounded-md border border-slate-300 bg-transparent px-3 py-2 outline-none placeholder:text-slate-400 focus:border-sky-600 focus:ring-2 focus:ring-sky-600/20 dark:border-slate-700"
        />
      </label>

      <div class="mt-3 flex items-center justify-between gap-4">
        <p role="alert" class="text-sm text-red-700 dark:text-red-400">
          {problem()}
        </p>

        <button
          type="submit"
          disabled={props.saving}
          class="rounded-md bg-sky-700 px-4 py-2 text-sm font-medium text-white hover:bg-sky-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700 disabled:opacity-60"
        >
          {props.saving ? 'Saving…' : 'Add note'}
        </button>
      </div>
    </form>
  );
}
