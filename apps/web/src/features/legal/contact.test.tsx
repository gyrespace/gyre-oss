import { render } from '@solidjs/web';
import { afterEach, expect, test } from 'vitest';
import Contact from './contact';
import { ContactLink } from './legal-links';

let dispose: (() => void) | undefined;

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
});

function show(page: () => unknown) {
  const container = document.createElement('div');
  document.body.append(container);
  dispose = render(page as () => never, container);
  return container.textContent ?? '';
}

test('the contact page gives the address to write to', () => {
  const text = show(() => <Contact />);

  expect(document.querySelector('h1')?.textContent).toBe('Contact us');
  expect(text).toContain('admin@gyrespace.com');
  expect(
    document.querySelector('a[href="mailto:admin@gyrespace.com"]')?.textContent
  ).toBe('admin@gyrespace.com');
  // A page to reach us is not a policy: it has no date of last change.
  expect(text).not.toContain('Last updated');
});

test('the footer’s contact link opens the contact page', () => {
  show(() => <ContactLink />);

  const link = document.querySelector('a');
  expect(link?.textContent?.trim()).toBe('Contact us');
  expect(link?.getAttribute('href')).toBe('/contact');
});
