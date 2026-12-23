import { For } from 'solid-js';
import { textBlocks } from '../core/email';

type EmailTextProps = {
  /** The message as plain text. */
  body: string;
};

/**
 * A plain-text message laid out for reading: paragraphs, quoted text set
 * apart, and web addresses as links. Everything is rendered as text; the
 * only markup is what this component adds.
 */
export function EmailText(props: EmailTextProps) {
  return (
    <div class="max-w-[70ch] space-y-4 leading-relaxed">
      <For
        each={textBlocks(props.body)}
        fallback={
          <p class="text-slate-500 dark:text-slate-400">
            This message has no text to show.
          </p>
        }
      >
        {(block) => (
          <p
            class={[
              'break-words',
              {
                'border-l-2 border-slate-300 pl-3 text-slate-500 dark:border-slate-700 dark:text-slate-400':
                  block.quoted,
              },
            ]}
          >
            <For each={block.lines}>
              {(line, index) => (
                <>
                  {index() > 0 && <br />}
                  <For each={line}>
                    {(segment) =>
                      segment.kind === 'link' ? (
                        // A new tab that cannot reach back into this one
                        // and is not told where the click came from.
                        <a
                          href={segment.href}
                          target="_blank"
                          rel="noopener noreferrer"
                          class="text-sky-700 underline underline-offset-2 dark:text-sky-400"
                        >
                          {segment.label}
                        </a>
                      ) : (
                        segment.text
                      )
                    }
                  </For>
                </>
              )}
            </For>
          </p>
        )}
      </For>
    </div>
  );
}
