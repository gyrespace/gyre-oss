import { createSignal, Show } from 'solid-js';
import { MAX_NAME_CHARS, nameProblem } from '../core/user';
import { Avatar } from './avatar';

type ProfileFormProps = {
  /** The name shown now. The field starts with it. */
  name: string;
  /** The account's email address, from Google. Shown, not editable. */
  email: string;
  /** True while a submitted name is being saved. */
  saving: boolean;
  /** Save the name. Resolves to `null` when saved, or to why not. */
  onSave: (name: string) => Promise<string | null>;
  /** The letter shown when there is no picture. */
  initial: string;
  /** The profile picture's address, or `null` when there is none. */
  avatarUrl: string | null;
  /** True while the picture is being changed or removed. */
  changingPicture: boolean;
  /** Use the chosen file as the picture. Resolves like `onSave`. */
  onPicture: (file: File) => Promise<string | null>;
  /** Remove the picture. Resolves like `onSave`. */
  onRemovePicture: () => Promise<string | null>;
};

/** One row of a settings card: what it is on the left, its control on the right. */
const rowClass = 'flex items-center justify-between gap-6 py-4';

const quietButtonClass =
  'rounded-full border border-slate-300 px-3 py-1.5 text-sm font-medium hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800';

/**
 * The profile card: the picture, the email to read and the display name
 * to change, one row each.
 */
export function ProfileForm(props: ProfileFormProps) {
  // Starts as the current name and follows it until the person types.
  const [name, setName] = createSignal(() => props.name);
  const [problem, setProblem] = createSignal<string | null>(null);
  const [saved, setSaved] = createSignal(false);
  const [pictureProblem, setPictureProblem] = createSignal<string | null>(null);

  const choosePicture = async (input: HTMLInputElement) => {
    const file = input.files?.[0];
    // Choosing the same file again should still do something.
    input.value = '';

    if (!file) {
      return;
    }

    setPictureProblem(await props.onPicture(file));
  };

  const removePicture = async () => {
    setPictureProblem(await props.onRemovePicture());
  };

  const submit = async (event: SubmitEvent) => {
    event.preventDefault();
    setSaved(false);

    const found = nameProblem(name());
    setProblem(found);

    if (found !== null) {
      return;
    }

    const failure = await props.onSave(name());
    setProblem(failure);
    setSaved(failure === null);
  };

  return (
    <form
      onSubmit={submit}
      class="divide-y divide-slate-200 rounded-2xl border border-slate-200 bg-white px-5 shadow-sm dark:divide-slate-800 dark:border-slate-800 dark:bg-slate-900"
    >
      <div class={rowClass}>
        <div>
          <p class="text-sm font-medium">Profile picture</p>
          <p class="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
            PNG, JPEG or WebP. It is cropped to a square.
          </p>
          <Show when={pictureProblem()}>
            <p role="alert" class="mt-1 text-sm text-red-700 dark:text-red-400">
              {pictureProblem()}
            </p>
          </Show>
        </div>

        <div class="flex shrink-0 items-center gap-3">
          <Avatar
            url={props.avatarUrl}
            initial={props.initial}
            class="size-12 text-xl"
          />
          {/* A real button would submit the form; the label opens the file
              chooser instead, and the input stays reachable by keyboard. */}
          <label
            class={`${quietButtonClass} cursor-pointer has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-offset-2 has-[:focus-visible]:outline-sky-700`}
          >
            {props.changingPicture
              ? 'Saving…'
              : props.avatarUrl
                ? 'Change picture'
                : 'Add picture'}
            <input
              type="file"
              name="picture"
              accept="image/png,image/jpeg,image/webp"
              disabled={props.changingPicture}
              onChange={(event) => choosePicture(event.currentTarget)}
              class="sr-only"
            />
          </label>
          <Show when={props.avatarUrl}>
            <button
              type="button"
              onClick={removePicture}
              disabled={props.changingPicture}
              class="rounded-full px-3 py-1.5 text-sm font-medium text-slate-600 hover:bg-slate-100 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700 disabled:opacity-60 dark:text-slate-400 dark:hover:bg-slate-800"
            >
              Remove
            </button>
          </Show>
        </div>
      </div>

      <div class={rowClass}>
        <div>
          <p class="text-sm font-medium">Email</p>
          <p class="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
            Your Google account’s address. Change it with Google.
          </p>
        </div>
        <p class="truncate text-sm text-slate-700 dark:text-slate-300">
          {props.email}
        </p>
      </div>

      <label class={rowClass}>
        <span>
          <span class="block text-sm font-medium">Name</span>
          <span
            id="profile-name-hint"
            class="mt-0.5 block text-xs text-slate-500 dark:text-slate-400"
          >
            How Gyre shows you. Signing in with Google again keeps it.
          </span>
        </span>
        <input
          name="name"
          value={name()}
          onInput={(event) => {
            setName(event.currentTarget.value);
            setSaved(false);
          }}
          maxlength={MAX_NAME_CHARS}
          autocomplete="name"
          placeholder="Enter your name"
          required
          aria-invalid={problem() !== null ? 'true' : 'false'}
          aria-describedby="profile-name-hint"
          class="w-full max-w-xs rounded-full border border-slate-300 bg-transparent px-4 py-1.5 text-sm outline-none focus:border-sky-600 focus:ring-2 focus:ring-sky-600/20 dark:border-slate-700"
        />
      </label>

      <div class="flex items-center justify-between gap-4 py-3">
        <p class="text-sm" aria-live="polite">
          <Show when={problem()}>
            <span role="alert" class="text-red-700 dark:text-red-400">
              {problem()}
            </span>
          </Show>
          <Show when={saved()}>
            <span class="text-emerald-700 dark:text-emerald-400">Saved.</span>
          </Show>
        </p>

        <button
          type="submit"
          disabled={props.saving}
          class="rounded-full bg-sky-700 px-4 py-1.5 text-sm font-medium text-white hover:bg-sky-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-700 disabled:opacity-60"
        >
          {props.saving ? 'Saving…' : 'Save'}
        </button>
      </div>
    </form>
  );
}
