import { render } from '@solidjs/web';
import { afterEach, expect, test, vi } from 'vitest';
import type { AboutSource } from '../context/about-context';
import { AboutContext } from '../context/about-context';
import type { Release } from '../core/release';
import { RELEASE_NOTES } from '../core/release-notes';
import { createAbout } from '../primitives/create-about';
import { createFakeAboutSource } from '../tests/fake-about-source';
import { AboutView } from './about-view';

const release: Release = { version: '0.1.0', commit: 'a1b2c3d' };

let dispose: (() => void) | undefined;

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
});

/** Settings' About tab, the way the app shows it. */
function mount(source: AboutSource, onReload = () => {}) {
  const container = document.createElement('div');
  document.body.append(container);

  dispose = render(
    () => (
      <AboutContext value={createAbout(source)}>
        <AboutView onReload={onReload} />
      </AboutContext>
    ),
    container
  );
}

/** The value shown beside `name`. */
function shown(name: string) {
  const row = [...document.querySelectorAll('dt')].find(
    (term) => term.textContent === name
  );
  return row?.nextElementSibling?.textContent;
}

test('shows the web app’s release, and not the server’s', async () => {
  mount(createFakeAboutSource(release, release));

  await vi.waitFor(() => expect(shown('Web app')).toBe('0.1.0'));
  expect(shown('Server')).toBeUndefined();
  expect(
    [...document.querySelectorAll('dt')].map((term) => term.textContent)
  ).toEqual(['Web app']);
  expect(document.querySelector('[role="status"]')).toBeNull();
});

test('a page from another release offers to reload', async () => {
  const onReload = vi.fn();
  mount(
    createFakeAboutSource(release, { version: '0.1.0', commit: 'f0e1d2c' }),
    onReload
  );

  await vi.waitFor(() =>
    expect(document.querySelector('[role="status"]')?.textContent).toContain(
      'different release'
    )
  );
  document.querySelector<HTMLButtonElement>('[role="status"] button')?.click();
  expect(onReload).toHaveBeenCalledOnce();
});

test('when the server cannot be asked, the web app’s release still shows', async () => {
  mount(createFakeAboutSource(release, new Error('offline')));

  await vi.waitFor(() => expect(shown('Web app')).toBe('0.1.0'));
  expect(document.body.textContent).not.toContain('Could not check');
  expect(document.querySelector('[role="status"]')).toBeNull();
});

test('every release is listed, each folding its notes under it', async () => {
  const current: Release = { version: '1.1.0', commit: 'a1b2c3d' };
  mount(createFakeAboutSource(current, current));

  const list = await vi.waitFor(() => {
    const found = document.querySelector('[aria-label="Release history"]');
    expect(found).not.toBeNull();
    return found as HTMLElement;
  });
  const summaries = [...list.querySelectorAll('summary')].map(
    (summary) => summary.textContent
  );
  expect(summaries).toHaveLength(RELEASE_NOTES.length);
  expect(summaries[0]).toContain(`What’s new in ${RELEASE_NOTES[0]?.version}`);
  expect(summaries.filter((text) => text?.includes('This version'))).toEqual([
    '›What’s new in 1.1.0This version',
  ]);

  const details = [...list.querySelectorAll('details')].find((found) =>
    found.querySelector('summary')?.textContent?.includes('1.1.0')
  ) as HTMLDetailsElement;
  expect(details.open).toBe(false);
  details.querySelector('summary')?.click();
  await vi.waitFor(() => expect(details.open).toBe(true));
  expect(
    [...details.querySelectorAll('li')].map((item) => item.textContent)
  ).toEqual(['Improved importing speed']);
});

test('a release without notes marks none as this version', async () => {
  mount(createFakeAboutSource(release, release));

  await vi.waitFor(() => expect(shown('Web app')).toBeTruthy());
  expect(document.querySelectorAll('details')).toHaveLength(
    RELEASE_NOTES.length
  );
  expect(document.body.textContent).not.toContain('This version');
});
