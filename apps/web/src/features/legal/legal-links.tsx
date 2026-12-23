import { paths } from '@app/routes/router';

type LegalLinksProps = {
  /** Extra classes for the row, for where it sits. */
  class?: string;
};

const linkClass =
  'hover:text-slate-800 hover:underline aria-[current=page]:text-slate-800 dark:hover:text-slate-200 dark:aria-[current=page]:text-slate-200';

/** The Privacy Policy and Terms of Service, as a small row of links. */
export function LegalLinks(props: LegalLinksProps) {
  return (
    <nav
      aria-label="Policies"
      class={`flex flex-wrap gap-x-3 gap-y-1 text-xs text-slate-500 dark:text-slate-400 ${props.class ?? ''}`}
    >
      <a href={String(paths.privacy)} class={linkClass}>
        Privacy Policy
      </a>
      <a href={String(paths.terms)} class={linkClass}>
        Terms of service
      </a>
    </nav>
  );
}

/** The way to reach us, for the corner of the footer. */
export function ContactLink() {
  return (
    <a
      href={String(paths.contact)}
      class={`text-xs text-slate-500 dark:text-slate-400 ${linkClass}`}
    >
      Contact us
    </a>
  );
}
