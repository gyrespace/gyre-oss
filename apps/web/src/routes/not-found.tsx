import { paths } from './router';

export default function NotFound() {
  return (
    <section class="py-16 text-center">
      <h1 class="text-2xl font-semibold">Page not found</h1>
      <p class="mt-2 text-slate-600 dark:text-slate-400">
        There is nothing at this address.
      </p>
      <a
        href={paths()}
        class="mt-6 inline-block font-medium text-sky-700 underline underline-offset-4 dark:text-sky-400"
      >
        Back to the inbox
      </a>
    </section>
  );
}
