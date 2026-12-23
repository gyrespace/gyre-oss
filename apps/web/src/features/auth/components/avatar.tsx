import { Show } from 'solid-js';

type AvatarProps = {
  /** The picture's address, or `null` to show the initial instead. */
  url: string | null;
  /** The letter shown when there is no picture. */
  initial: string;
  /** Size and text classes, such as `size-8 text-sm`. */
  class: string;
};

/**
 * A person's profile picture, or their initial on a coloured circle.
 * Decorative: wherever it appears, their name is said beside it or in a
 * label.
 */
export function Avatar(props: AvatarProps) {
  return (
    <Show
      when={props.url}
      fallback={
        <span
          aria-hidden="true"
          class={`flex items-center justify-center rounded-full bg-sky-700 font-medium text-white ${props.class}`}
        >
          {props.initial}
        </span>
      }
    >
      {(url) => (
        <img
          src={url()}
          alt=""
          class={`rounded-full object-cover ${props.class}`}
        />
      )}
    </Show>
  );
}
