import { render } from '@solidjs/web';
import { afterEach, expect, test } from 'vitest';
import { LegalLinks } from './legal-links';
import Privacy from './privacy';
import Terms from './terms';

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

test('the privacy policy makes the statements Google reviews for Gmail access', () => {
  const text = show(() => <Privacy />);

  // The Limited Use statement, linking to Google's policy.
  expect(text).toContain(
    'use and transfer of information received from Google APIs adheres to the'
  );
  expect(text).toContain('including the Limited Use requirements');
  const policyLink = document.querySelector(
    'a[href="https://developers.google.com/terms/api-services-user-data-policy"]'
  );
  expect(policyLink).not.toBeNull();

  // What is used, and what is not done with it.
  expect(text).toContain('gmail.modify');
  expect(text).toContain('not used for advertising');
  expect(text).toContain('train artificial intelligence or machine learning');
  expect(text).toContain('We do not sell your information');

  // How to leave, and who to ask. Settings' Delete account section no
  // longer explains this, so the policy is where it is said.
  expect(text).toContain('your Gmail itself is not changed');
  expect(text).toContain(
    'Deleting your account also withdraws the permission you gave Gyre in Google'
  );
  expect(
    document.querySelector('a[href="https://myaccount.google.com/connections"]')
  ).not.toBeNull();
  expect(
    document.querySelector('a[href="mailto:admin@gyrespace.com"]')
  ).not.toBeNull();
});

test('the privacy policy says server logs are deleted after 14 days', () => {
  // Keep this the same as how long the server keeps its logs.
  const text = show(() => <Privacy />);

  expect(text).toContain('Server logs');
  expect(text).toContain('your IP address');
  expect(text).toContain('are deleted after 14 days');
  expect(text).toContain(
    'deleted automatically 14 days after they are written'
  );
});

test('the privacy policy matches what Gyre does with sent, answered and deleted mail', () => {
  const text = show(() => <Privacy />);

  // Replying and forwarding fetch the original, without storing it.
  expect(text).toContain('or when you reply to it or forward it');
  // A sent message's details are copied like any other message's.
  expect(text).toContain('Gyre does not store their text');
  // Deletions in Gmail reach Gyre only while the person uses it with a
  // live Gmail permission (emails_inbound's sync task).
  expect(text).toContain('Gyre checks only while you are using it');
});

test('the terms link to the privacy policy and give a contact', () => {
  const text = show(() => <Terms />);

  expect(text).toContain('Terms of Service');
  expect(document.querySelector('a[href="/privacy"]')).not.toBeNull();
  expect(
    document.querySelector('a[href="mailto:admin@gyrespace.com"]')
  ).not.toBeNull();
});

test('the policy links point to both pages', () => {
  show(() => <LegalLinks />);

  const links = [
    ...document.querySelectorAll('nav[aria-label="Policies"] a'),
  ].map((link) => [link.textContent, link.getAttribute('href')]);
  expect(links).toEqual([
    ['Privacy Policy', '/privacy'],
    ['Terms of service', '/terms'],
  ]);
});

test('both policies say what Gyre changes in Gmail', () => {
  const privacy = show(() => <Privacy />);
  expect(privacy).toContain(
    'The only changes Gyre makes to the mail already in your Gmail'
  );
  expect(privacy).toContain('to star or unstar it when you click its star');
  expect(privacy).toContain('Gyre does not delete mail permanently');
  dispose?.();

  const terms = show(() => <Terms />);
  expect(terms).toContain('to mark your mail as read in Gmail');
  expect(terms).toContain('star or unstar it');
  expect(terms).toContain('moves it to Trash in Gmail');
});
