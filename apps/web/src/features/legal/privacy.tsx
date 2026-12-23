import { CONTACT_EMAIL, LegalPage } from './legal-page';

/**
 * The Privacy Policy, as the app mounts it at `/privacy`. Public.
 *
 * Every statement here describes what the code does. Change it in the same
 * change as the behaviour it describes: Google's review compares the two.
 */
export default function Privacy() {
  return (
    <LegalPage title="Privacy Policy" updated="December 18, 2026">
      <p>
        Gyre (“we”, “us”) is a web app that shows your Gmail and your notes in
        one place. This policy explains what information Gyre handles, why, and
        the choices you have. It applies to gyrespace.com.
      </p>

      <h2>What we collect</h2>
      <ul>
        <li>
          <strong>Your Google account’s basic profile</strong>, when you sign in
          with Google: your name, email address and Google’s identifier for your
          account.
        </li>
        <li>
          <strong>Your Gmail data</strong>, if you allow Gyre to access Gmail
          when you sign in:
          <ul>
            <li>
              For every message in your mailbox (including Spam and Trash): the
              sender, the recipients, the subject, Gmail’s short preview of the
              text, the date, whether it is read or starred, which conversation
              it belongs to, and which of Gmail’s folders and of your own labels
              it is in. We also keep the names of the labels you created in
              Gmail.
            </li>
            <li>
              The full text of a message, and its images, only while you have it
              open, or when you reply to it or forward it and Gyre includes it
              in your message. They are fetched from Gmail at that moment and
              not stored.
            </li>
            <li>
              Messages you write in Gyre, which are handed to Gmail to send.
              Gyre does not store their text; once Gmail has sent one, Gyre
              keeps the same details of it as of any other message in your
              mailbox, listed above.
            </li>
          </ul>
        </li>
        <li>
          <strong>What you add</strong>: the display name and profile picture
          you set in Gyre, and the notes you write.
        </li>
        <li>
          <strong>Cookies</strong>: only the ones sign-in needs, to keep you
          signed in and to protect the sign-in step. No advertising or analytics
          cookies, and no tracking across other websites.
        </li>
        <li>
          <strong>Server logs</strong>: when your browser contacts Gyre, our
          servers record your IP address, your browser’s type, the time, and
          which page or address was requested (without its query), along with
          Gyre’s own technical messages. They are used only to keep Gyre running
          and secure, and are deleted after 14 days.
        </li>
      </ul>

      <h2>How we use it</h2>
      <p>
        Only to provide Gyre’s features to you: to show your mail, folders,
        labels and conversations, open the messages you choose, mark
        conversations as read when you open them, mark the ones you select as
        read or unread, star and unstar them, move the ones you delete to
        Gmail’s Trash, send the messages you write, and keep your notes and
        profile. Gyre reads your mailbox only while you are signed in with Gmail
        access, and sends mail only when you press Send.
      </p>
      <p>
        We do not sell your information, show you advertising, or use your
        information to train artificial intelligence or machine learning models.
      </p>

      <h2>Google user data</h2>
      <p>
        Gyre’s use and transfer of information received from Google APIs adheres
        to the{' '}
        <a
          href="https://developers.google.com/terms/api-services-user-data-policy"
          target="_blank"
          rel="noopener noreferrer"
        >
          Google API Services User Data Policy
        </a>
        , including the Limited Use requirements. In particular:
      </p>
      <ul>
        <li>
          Gmail data is used only to provide the features you can see in Gyre.
        </li>
        <li>
          It is not transferred to anyone, except as needed to provide those
          features, to comply with the law, or as part of a merger or sale of
          Gyre with your notice.
        </li>
        <li>It is not used for advertising.</li>
        <li>
          No person reads it, unless you ask us to (for example, to help with a
          problem), it is needed for security or to investigate abuse, or the
          law requires it.
        </li>
      </ul>
      <p>
        Gyre asks Google for permission to read, compose and send your mail and
        to organise it (the <code>gmail.modify</code> permission). It cannot
        permanently delete mail. The only changes Gyre makes to the mail already
        in your Gmail, in Gmail as well as in Gyre, are to mark it as read when
        you open a conversation, to mark it as read or unread when you select
        conversations and choose Read or Unread, to star or unstar it when you
        click its star, and to move it to Gmail’s Trash when you select
        conversations and choose Delete. Gyre does not delete mail permanently:
        you can put it back from Trash in Gmail, until Gmail itself deletes it,
        usually after 30 days. Google’s permission lasts about an hour after
        each sign-in; Gyre keeps it only in its server’s memory, never writes it
        to storage, and does not ask Google for ongoing access.
      </p>

      <h2>How we protect it</h2>
      <ul>
        <li>All connections to Gyre and to its database are encrypted.</li>
        <li>
          The sender, recipients, subject, preview and label names we store are
          encrypted (AES-256) before they reach the database.
        </li>
        <li>
          Messages are shown in a sandbox that keeps their content from running
          code, and images in them are loaded through Gyre, so the sender’s
          servers do not learn your network address.
        </li>
        <li>Access to the servers is limited to the people who run Gyre.</li>
      </ul>

      <h2>Where it is kept, and for how long</h2>
      <p>
        Gyre runs on Amazon Web Services in the United States. Your information
        is kept for as long as you have an account, except server logs, which
        are deleted automatically 14 days after they are written, whether or not
        you still have an account. Message details are updated as your mailbox
        changes; a message you delete in Gmail is removed from Gyre at Gyre’s
        next check of your mailbox. Gyre checks only while you are using it and
        its Gmail permission lasts (about an hour after each sign-in), so a
        message you delete in Gmail while away stays listed in Gyre until you
        next use Gyre after signing in, or until you delete your account.
      </p>

      <h2>Your choices</h2>
      <ul>
        <li>
          <strong>Do not grant Gmail access</strong> at sign-in: you can still
          use notes, and no Gmail data is collected.
        </li>
        <li>
          <strong>Sign out</strong>: Gyre forgets its Gmail permission at once.
        </li>
        <li>
          <strong>Remove Gyre’s access</strong> at any time in your{' '}
          <a
            href="https://myaccount.google.com/connections"
            target="_blank"
            rel="noopener noreferrer"
          >
            Google account’s third-party connections
          </a>
          .
        </li>
        <li>
          <strong>Delete your data</strong>: choose <em>Delete account</em> in
          Settings, under Account. Your account and everything Gyre stores for
          it are deleted at once and cannot be recovered: the copy of your mail
          list, your label names, your notes, your name and your profile
          picture. Server logs are not part of your account: they are deleted 14
          days after they were written. You are signed out, and your Gmail
          itself is not changed. Deleting your account also withdraws the
          permission you gave Gyre in Google, when Gyre still holds it (for
          about an hour after you sign in); otherwise Gyre tells you so, and you
          remove it in your Google account, as described above. If you cannot
          sign in, email <a href={`mailto:${CONTACT_EMAIL}`}>{CONTACT_EMAIL}</a>{' '}
          from the address you sign in with, and we will delete it within 30
          days.
        </li>
      </ul>

      <h2>Children</h2>
      <p>
        Gyre is not meant for children under 13, and we do not knowingly collect
        their information.
      </p>

      <h2>Changes</h2>
      <p>
        If this policy changes, we will update the date above, and tell you in
        Gyre before any change that affects how your Gmail data is used.
      </p>

      <h2>Contact</h2>
      <p>
        Questions or requests:{' '}
        <a href={`mailto:${CONTACT_EMAIL}`}>{CONTACT_EMAIL}</a>.
      </p>
    </LegalPage>
  );
}
