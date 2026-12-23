import { CONTACT_EMAIL, LegalPage } from './legal-page';

/** How to reach us, as the app mounts it at `/contact`. Public. */
export default function Contact() {
  return (
    <LegalPage title="Contact us">
      <p>
        Questions about Gyre, your account or your data? Email us at{' '}
        <a href={`mailto:${CONTACT_EMAIL}`}>{CONTACT_EMAIL}</a>.
      </p>
    </LegalPage>
  );
}
