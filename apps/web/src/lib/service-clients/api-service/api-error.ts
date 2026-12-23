/** A failed API call, with a message that is safe to show to the user. */
export class ApiError extends Error {
  override name = 'ApiError';
}

const FALLBACK_MESSAGE = 'Something went wrong. Try again.';

/**
 * Turn whatever the generated client reports as `error` into an `ApiError`.
 *
 * The API answers failures with `{ message }`. Anything else (the network is
 * down, the proxy answered with HTML) gets a generic message, since its text
 * is not written for users.
 */
export function toApiError(error: unknown): ApiError {
  if (
    typeof error === 'object' &&
    error !== null &&
    'message' in error &&
    typeof error.message === 'string' &&
    !(error instanceof Error)
  ) {
    return new ApiError(error.message);
  }

  return new ApiError(FALLBACK_MESSAGE, { cause: error });
}
