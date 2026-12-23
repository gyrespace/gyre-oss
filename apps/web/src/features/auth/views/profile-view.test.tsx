import { render } from '@solidjs/web';
import { flush, Loading } from 'solid-js';
import { afterEach, expect, test, vi } from 'vitest';
import type { AuthSource } from '../context/session-context';
import { SessionContext } from '../context/session-context';
import type { User } from '../core/user';
import { createSession } from '../primitives/create-session';
import { createFakeAuthSource } from '../tests/fake-auth-source';
import { AccountView } from './profile-view';
import { SessionMenu } from './session-menu';

const ada: User = {
  id: 'user-1',
  email: 'ada@example.com',
  name: 'Ada Lovelace',
  avatarUrl: null,
};

let dispose: (() => void) | undefined;

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
});

/** Settings' Account tab under a header, the way the app shows it. */
function mount(source: AuthSource) {
  const container = document.createElement('div');
  document.body.append(container);

  const App = () => (
    <SessionContext value={createSession(source)}>
      <Loading>
        <header>
          <SessionMenu settingsHref="/settings" />
        </header>
        <AccountView />
      </Loading>
    </SessionContext>
  );

  dispose = render(() => <App />, container);
}

function nameField() {
  return document.querySelector<HTMLInputElement>('input[name="name"]');
}

function typeName(value: string) {
  const field = nameField();

  if (field) {
    field.value = value;
    field.dispatchEvent(new InputEvent('input', { bubbles: true }));
    // Apply the typing now, as a browser would before the next click.
    flush();
  }
}

function save() {
  document
    .querySelector('form')
    ?.dispatchEvent(
      new SubmitEvent('submit', { bubbles: true, cancelable: true })
    );
}

function accountLabel() {
  return document
    .querySelector('button[aria-haspopup="menu"]')
    ?.getAttribute('aria-label');
}

test('the page shows the current name to edit and the email to read', async () => {
  mount(createFakeAuthSource({ user: ada }).source);
  await vi.waitFor(() => expect(nameField()).not.toBeNull());

  expect(nameField()?.value).toBe('Ada Lovelace');
  expect(document.body.textContent).toContain('ada@example.com');
  // The email is not a field: it comes from Google.
  expect(document.querySelectorAll('input:not([type="file"])')).toHaveLength(1);
});

test('saving a new name updates it everywhere', async () => {
  const fake = createFakeAuthSource({ user: ada });
  mount(fake.source);
  await vi.waitFor(() => expect(nameField()).not.toBeNull());

  typeName('  Countess Lovelace ');
  save();

  await vi.waitFor(() => expect(document.body.textContent).toContain('Saved.'));
  expect(fake.renames()).toEqual(['  Countess Lovelace ']);
  // The header follows.
  await vi.waitFor(() =>
    expect(accountLabel()).toBe('Account: Countess Lovelace')
  );
});

test('an empty name is refused before anything is sent', async () => {
  const fake = createFakeAuthSource({ user: ada });
  mount(fake.source);
  await vi.waitFor(() => expect(nameField()).not.toBeNull());

  typeName('   ');
  save();

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('Enter a name.')
  );
  expect(fake.renames()).toEqual([]);
  expect(nameField()?.getAttribute('aria-invalid')).toBe('true');
});

test('a name the API refuses says why and keeps what was typed', async () => {
  const fake = createFakeAuthSource({ user: ada });
  mount(fake.source);
  await vi.waitFor(() => expect(nameField()).not.toBeNull());

  fake.failNextRename('the name must be a single line of visible text');
  typeName('Ada\u202Eecalevol');
  save();

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain(
      'the name must be a single line of visible text'
    )
  );
  expect(document.body.textContent).not.toContain('Saved.');
  expect(nameField()?.value).toBe('Ada\u202Eecalevol');
  expect(accountLabel()).toBe('Account: Ada Lovelace');
});

// ---- The profile picture --------------------------------------------------------

function pictureInput() {
  return document.querySelector<HTMLInputElement>('input[name="picture"]');
}

function choose(file: File) {
  const input = pictureInput();

  if (input) {
    Object.defineProperty(input, 'files', {
      value: [file],
      configurable: true,
    });
    input.dispatchEvent(new Event('change', { bubbles: true }));
  }
}

function headerAvatar() {
  return document.querySelector('button[aria-haspopup="menu"] img');
}

function removeButton() {
  return [...document.querySelectorAll('button')].find(
    (button) => button.textContent === 'Remove'
  );
}

const photo = () =>
  new File([new Uint8Array([137, 80, 78, 71])], 'me.png', {
    type: 'image/png',
  });

test('without a picture the initial shows and a picture can be added', async () => {
  mount(createFakeAuthSource({ user: ada }).source);
  await vi.waitFor(() => expect(pictureInput()).not.toBeNull());

  expect(headerAvatar()).toBeNull();
  expect(document.body.textContent).toContain('Add picture');
  expect(removeButton()).toBeUndefined();
  expect(pictureInput()?.getAttribute('accept')).toBe(
    'image/png,image/jpeg,image/webp'
  );
});

test('choosing a picture uploads it and shows it everywhere', async () => {
  const fake = createFakeAuthSource({ user: ada });
  mount(fake.source);
  await vi.waitFor(() => expect(pictureInput()).not.toBeNull());

  choose(photo());

  await vi.waitFor(() =>
    expect(headerAvatar()?.getAttribute('src')).toBe('/fake/avatar?v=1')
  );
  expect(fake.pictures()).toHaveLength(1);
  // The profile page shows it too, and offers to change or remove it.
  expect(document.querySelector('form img')?.getAttribute('src')).toBe(
    '/fake/avatar?v=1'
  );
  expect(document.body.textContent).toContain('Change picture');
  expect(removeButton()).toBeDefined();
});

test('removing the picture brings back the initial', async () => {
  const fake = createFakeAuthSource({
    user: { ...ada, avatarUrl: '/fake/avatar?v=0' },
  });
  mount(fake.source);
  await vi.waitFor(() => expect(removeButton()).toBeDefined());

  removeButton()?.dispatchEvent(new MouseEvent('click', { bubbles: true }));

  await vi.waitFor(() => expect(headerAvatar()).toBeNull());
  expect(document.body.textContent).toContain('Add picture');
});

test('a picture the API refuses says why and changes nothing', async () => {
  const fake = createFakeAuthSource({ user: ada });
  mount(fake.source);
  await vi.waitFor(() => expect(pictureInput()).not.toBeNull());

  fake.failNextPicture(
    'the picture could not be read; use a PNG, JPEG or WebP image'
  );
  choose(photo());

  await vi.waitFor(() =>
    expect(document.body.textContent).toContain('the picture could not be read')
  );
  expect(headerAvatar()).toBeNull();
});

// ---- Deleting the account -----------------------------------------------------

function buttonNamed(text: string) {
  return [...document.querySelectorAll('button')].find(
    (button) => button.textContent?.trim() === text
  );
}

test('deleting the account asks first, then signs the person out', async () => {
  const fake = createFakeAuthSource({ user: ada });
  mount(fake.source);
  await vi.waitFor(() => expect(buttonNamed('Delete account')).toBeDefined());

  // The first button only asks.
  buttonNamed('Delete account')?.click();
  flush();
  expect(fake.deletions()).toBe(0);
  const confirm = buttonNamed('Yes, delete my account');
  expect(document.activeElement).toBe(confirm);
  expect(document.body.textContent).toContain('This cannot be undone.');

  confirm?.click();

  await vi.waitFor(() => expect(fake.deletions()).toBe(1));
  // No one is signed in now: the account menu and the page are gone.
  await vi.waitFor(() => expect(accountLabel()).toBeUndefined());
  expect(buttonNamed('Delete account')).toBeUndefined();
});

test('cancelling deletes nothing', async () => {
  const fake = createFakeAuthSource({ user: ada });
  mount(fake.source);
  await vi.waitFor(() => expect(buttonNamed('Delete account')).toBeDefined());

  buttonNamed('Delete account')?.click();
  flush();
  buttonNamed('Cancel')?.click();
  flush();

  expect(fake.deletions()).toBe(0);
  expect(buttonNamed('Yes, delete my account')).toBeUndefined();
  expect(document.activeElement).toBe(buttonNamed('Delete account'));
  expect(accountLabel()).toBe('Account: Ada Lovelace');
});

test('a deletion that fails says why and keeps the person signed in', async () => {
  const fake = createFakeAuthSource({ user: ada });
  fake.failNextDelete('Something went wrong. Try again.');
  mount(fake.source);
  await vi.waitFor(() => expect(buttonNamed('Delete account')).toBeDefined());

  buttonNamed('Delete account')?.click();
  flush();
  buttonNamed('Yes, delete my account')?.click();

  await vi.waitFor(() =>
    expect(document.querySelector('[role="alert"]')?.textContent).toBe(
      'Something went wrong. Try again.'
    )
  );
  expect(fake.deletions()).toBe(0);
  expect(accountLabel()).toBe('Account: Ada Lovelace');
});

test('signing out from the Account tab ends the session', async () => {
  const fake = createFakeAuthSource({ user: ada });
  mount(fake.source);
  await vi.waitFor(() => expect(nameField()).not.toBeNull());

  const signOut = [
    ...document.querySelectorAll('main button, section button'),
  ].find((button) => button.textContent?.trim() === 'Sign out') as
    | HTMLButtonElement
    | undefined;
  expect(signOut).toBeDefined();
  signOut?.click();

  await vi.waitFor(() => expect(nameField()).toBeNull());
});
