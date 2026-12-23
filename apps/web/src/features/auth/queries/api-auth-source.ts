import { toApiError } from '@app/lib/service-clients/api-service/api-error';
import {
  currentUser,
  deleteAccount,
  logout,
  removeAvatar,
  type UserResponse,
  updateProfile,
} from '@app/lib/service-clients/api-service/generated';
import type { AuthSource } from '../context/session-context';
import { signInFailureFrom, type User } from '../core/user';
import { shrinkPicture } from './shrink-picture';

/** Where the API serves the signed-in user's picture. */
const AVATAR_PATH = '/api/auth/me/avatar';

/** Translate the API's wire shape into the feature's vocabulary. */
export function decodeUser(wire: UserResponse): User {
  return {
    id: wire.id,
    email: wire.email,
    name: wire.name,
    // The time it was set is part of the address, so a new picture is
    // fetched again instead of shown from the browser's memory.
    avatarUrl: wire.avatar_updated_at
      ? `${AVATAR_PATH}?v=${encodeURIComponent(wire.avatar_updated_at)}`
      : null,
  };
}

/** The user from a JSON answer, or the error it carries. */
async function userFrom(response: Response): Promise<User> {
  const body: unknown = await response.json().catch(() => null);

  if (!response.ok) {
    throw toApiError(body);
  }

  return decodeUser(body as UserResponse);
}

/** The auth source the running app uses: the HTTP API. */
export const apiAuthSource: AuthSource = {
  async currentUser() {
    const { data, error, response } = await currentUser();

    // 401 is the API's ordinary answer for "no one is signed in".
    if (response?.status === 401) {
      return null;
    }

    if (data === undefined) {
      throw toApiError(error);
    }

    return decodeUser(data);
  },

  async signOut() {
    const { error, response } = await logout();

    // A successful sign-out has no body, so success is read from the status.
    if (!response?.ok) {
      throw toApiError(error);
    }
  },

  async rename(name) {
    const { data, error } = await updateProfile({ body: { name } });

    if (data === undefined) {
      throw toApiError(error);
    }

    return decodeUser(data);
  },

  preparePicture: shrinkPicture,

  // The generated client would send a file as JSON; this is raw bytes.
  async setPicture(picture) {
    const response = await fetch(AVATAR_PATH, {
      method: 'PUT',
      body: picture,
      headers: { 'Content-Type': picture.type || 'application/octet-stream' },
      credentials: 'same-origin',
    }).catch((cause) => {
      throw toApiError(cause);
    });

    return userFrom(response);
  },

  async removePicture() {
    const { data, error } = await removeAvatar();

    if (data === undefined) {
      throw toApiError(error);
    }

    return decodeUser(data);
  },

  async deleteAccount() {
    const { data, error } = await deleteAccount();

    if (data === undefined) {
      throw toApiError(error);
    }

    return { googleAccessRevoked: data.google_access_revoked };
  },

  // The API redirects to Google from here. It is a page navigation, not a
  // fetch: the browser has to leave for Google's sign-in page.
  signInUrl: '/api/auth/google/login',

  signInFailure() {
    return signInFailureFrom(window.location.search);
  },
};
