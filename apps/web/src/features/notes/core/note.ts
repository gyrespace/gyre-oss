/** A stored note. */
export type Note = {
  readonly id: string;
  readonly title: string;
  readonly body: string;
  readonly createdAt: Date;
};

/** What the user has typed for a note that is not stored yet. */
export type NoteDraft = {
  readonly title: string;
  readonly body: string;
};

/**
 * What stops `draft` from being saved, or `null` when nothing does.
 *
 * Only what the user can fix before a round trip is checked here. The API
 * validates again and owns the length limits.
 */
export function draftProblem(draft: NoteDraft): string | null {
  if (draft.title.trim() === '') {
    return 'Give the note a title.';
  }

  return null;
}
