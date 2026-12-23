/** What changed in one release, as the About section lists it. */
export type ReleaseNotes = {
  /** The version, such as `1.1.0`. */
  readonly version: string;
  /** What is new, one short line each. */
  readonly points: readonly string[];
};

/** Every release's notes, newest first. Add the next release at the top. */
export const RELEASE_NOTES: readonly ReleaseNotes[] = [
  {
    version: '2.0.0',
    points: [
      'Select emails in the mail list with checkboxes, or pick a group from the select menu',
      'Mark the selected emails as read or unread, or delete them to Gmail’s Trash',
      'Star and unstar emails from the mail list',
      'Opening a conversation marks it as read in Gmail',
      'An opened email has a shorter address and fills more of the screen',
    ],
  },
  {
    version: '1.3.0',
    points: [
      'Settings › Account shows whether Gyre can reach your Gmail',
      'Deleting your account also withdraws Gyre’s access to your Google account',
      'The sign-in page explains what Gyre is, what it does and what it protects',
      'A light/dark switch at the top right of the sign-in page',
    ],
  },
  {
    version: '1.2.4',
    points: [
      'Server logs are deleted after 14 days, and the Privacy Policy says so',
      'The Privacy Policy describes more exactly what Gyre does with your mail',
      'The footer’s link now reads “Privacy Policy”',
    ],
  },
  {
    version: '1.2.3',
    points: [
      'About lists every release, each with its changes in a dropdown',
      'About shows only the version number',
    ],
  },
  {
    version: '1.2.2',
    points: ['Mail imports steadily, without pausing for Gmail’s limits'],
  },
  { version: '1.2.1', points: ['Faster importing of your mail'] },
  {
    version: '1.2.0',
    points: [
      'A Contact us page, linked from the footer',
      'Loading screens instead of blank pages while the app and your inbox load',
      'Deleting your account is faster',
      'Images in your emails are no longer kept in your browser',
    ],
  },
  {
    version: '1.1.1',
    points: ['The inbox no longer shows a progress line while importing'],
  },
  { version: '1.1.0', points: ['Improved importing speed'] },
  {
    version: '1.0.0',
    points: [
      'Reply and Forward under each email, with the original quoted',
      'A Settings page with Account and Appearance sections',
      'The app stays one screen tall and scrolls inside',
      'The app’s version in Settings’ About section',
    ],
  },
];

/** The notes for `version`, or `null` when it has none. */
export function notesFor(
  version: string,
  notes: readonly ReleaseNotes[] = RELEASE_NOTES
): ReleaseNotes | null {
  return notes.find((entry) => entry.version === version) ?? null;
}

/** `notes` sorted by version number, the latest first. */
export function newestFirst(
  notes: readonly ReleaseNotes[]
): readonly ReleaseNotes[] {
  const parts = (version: string) => version.split('.').map(Number);
  return [...notes].sort((a, b) => {
    const [left, right] = [parts(a.version), parts(b.version)];
    for (let i = 0; i < Math.max(left.length, right.length); i++) {
      const difference = (right[i] ?? 0) - (left[i] ?? 0);
      if (difference !== 0) return difference;
    }
    return 0;
  });
}
