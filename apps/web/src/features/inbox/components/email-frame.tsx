import { createSignal, onSettled } from 'solid-js';

type EmailFrameProps = {
  /** The address of the page that shows the email's HTML version. */
  src: string;
};

/** The frame's height before its content has been measured. */
const INITIAL_HEIGHT_PX = 240;

/**
 * Shows an email's HTML version in a frame, as tall as its content.
 *
 * The email's markup is the sender's, so it is kept apart from the app: it
 * lives in a document of its own that the API serves sandboxed, and this
 * frame repeats the sandbox. Scripts cannot run in it and it cannot touch
 * the page around it. `allow-same-origin` is there only so this component
 * can measure the content; with scripts off it gives the content nothing.
 */
export function EmailFrame(props: EmailFrameProps) {
  const [height, setHeight] = createSignal(INITIAL_HEIGHT_PX);
  let observer: ResizeObserver | undefined;

  const fitToContent = (frame: HTMLIFrameElement) => {
    const page = frame.contentDocument?.documentElement;

    if (!page) {
      return;
    }

    const resize = () => setHeight(page.scrollHeight);
    resize();

    // Images arriving later make the content taller.
    observer?.disconnect();
    observer = new ResizeObserver(resize);
    observer.observe(page);
  };

  onSettled(() => () => observer?.disconnect());

  return (
    <iframe
      src={props.src}
      title="Message"
      sandbox="allow-same-origin allow-popups allow-popups-to-escape-sandbox"
      referrerpolicy="no-referrer"
      onLoad={(event) => fitToContent(event.currentTarget)}
      style={{ height: `${height()}px` }}
      class="block w-full rounded-lg border-0 bg-white"
    />
  );
}
