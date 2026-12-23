import { paths } from '@app/routes/router';
import { CONTACT_EMAIL, LegalPage } from './legal-page';

/** The Terms of Service, as the app mounts them at `/terms`. Public. */
export default function Terms() {
  return (
    <LegalPage title="Terms of Service" updated="December 18, 2026">
      <p>
        These terms apply when you use Gyre at gyrespace.com (“Gyre”, “we”,
        “us”). By signing in, you agree to them. If you do not agree, do not use
        Gyre.
      </p>

      <h2>Your account</h2>
      <p>
        You sign in with a Google account, which must be yours. You are
        responsible for what happens under your account, and for keeping your
        Google account secure.
      </p>

      <h2>Your Gmail</h2>
      <p>
        If you let Gyre access your Gmail, you authorise Gyre to read your mail,
        to send the messages you write, to mark your mail as read in Gmail when
        you open it, and, when you ask, to mark it as read or unread, star or
        unstar it, or move it to Gmail’s Trash, as described in the{' '}
        <a href={String(paths.privacy)}>Privacy Policy</a>. You can withdraw
        that access at any time in your Google account. Messages you send
        through Gyre are your own, and you are responsible for them. Deleting
        mail in Gyre moves it to Trash in Gmail; Gyre does not delete it
        permanently, but Gmail does so itself after a time, usually 30 days.
      </p>

      <h2>Acceptable use</h2>
      <p>You agree not to use Gyre to:</p>
      <ul>
        <li>send spam, phishing or other unwanted or deceptive mail;</li>
        <li>break the law, or infringe anyone’s rights;</li>
        <li>
          access accounts or data that are not yours, or try to get around
          Gyre’s security or limits;
        </li>
        <li>disrupt Gyre or the services it relies on, including Gmail.</li>
      </ul>
      <p>We may suspend or close an account that breaks these rules.</p>

      <h2>Your content</h2>
      <p>
        Your mail, notes and other content remain yours. You give us only the
        permission needed to store and show them to you, as Gyre’s features
        require.
      </p>

      <h2>The service</h2>
      <p>
        We work to keep Gyre available and secure, but it is provided “as is”,
        without warranties of any kind. Gyre may change, and features may be
        added or removed. Gmail is provided by Google under its own terms, and
        Gyre depends on Google’s services being available.
      </p>

      <h2>Liability</h2>
      <p>
        To the extent the law allows, we are not liable for indirect, incidental
        or consequential damages, or for lost data or profits, arising from your
        use of Gyre. Nothing in these terms limits liability that cannot be
        limited by law.
      </p>

      <h2>Ending</h2>
      <p>
        You can stop using Gyre at any time, and delete your account in
        Settings, under Account, or by emailing{' '}
        <a href={`mailto:${CONTACT_EMAIL}`}>{CONTACT_EMAIL}</a>. We may end the
        service, with notice where we can.
      </p>

      <h2>Changes</h2>
      <p>
        We may update these terms. We will change the date above, and tell you
        in Gyre before a significant change takes effect. Using Gyre after that
        means you accept the new terms.
      </p>

      <h2>Contact</h2>
      <p>
        Questions: <a href={`mailto:${CONTACT_EMAIL}`}>{CONTACT_EMAIL}</a>.
      </p>
    </LegalPage>
  );
}
