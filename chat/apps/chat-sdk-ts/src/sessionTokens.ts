import type { Narrowing, SessionTokenResponse } from '@sskrc/chat-types/sessionTokens';
import type { ChatClient } from './client.js';
import { isChatServerError } from './errors.js';

export interface SessionTokensOptions {
  /** How long a token lives. Default 30 minutes (the server takes 1 second to a day). */
  ttlSeconds?: number;
  /** A token with less than this left is made anew. Default 2 minutes. */
  renewBeforeSeconds?: number;
  /**
   * How much narrower than the app's own token a user's is: required, so that the width of what is given
   * out is a choice and not what happens when nothing is said. `'inherit'` is the app's own width (what
   * the chat server calls an empty `narrow`): use it only where the user may have all that the app's token
   * has. Whatever this says, a short token is never an admin's, is counted among the app's token's turns
   * (its `rate_per_minute` and `concurrency`), and skips no confirmation unless `skip_confirmation: true`
   * is said here (on an app's token that may). A narrowing wider than the token is refused
   * (`narrowing_widens`): it is not made narrower here.
   */
  narrow: Narrowing | 'inherit';
  /** The clock, in seconds since the epoch (tests). */
  now?: () => number;
}

/**
 * The short tokens of the users of an app (`POST /v1/session-tokens`): one for each user, kept while it
 * has time left. A user's token is what the user's screen is given when it talks to the chat server
 * itself (the app's own token never leaves the server), and what the server uses when it runs a turn for
 * the user, so the user's turns, cards and files are the user's.
 *
 * What a token is, the app decides before any is made: the user's name (the argument of `get`), how long
 * it lives (`ttlSeconds`) and how narrow it is (`narrow`). The screen is given what `get` answers, never
 * more.
 */
export class SessionTokens {
  // `#`, not `private`: the tokens are in it, and a TypeScript `private` is an ordinary property at run time (RS-26).
  readonly #held = new Map<string, Promise<SessionTokenResponse>>();
  private readonly ttl: number;
  private readonly renewBefore: number;
  private readonly now: () => number;

  constructor(
    private readonly client: ChatClient,
    private readonly options: SessionTokensOptions,
  ) {
    if (!options || (options.narrow !== 'inherit' && (typeof options.narrow !== 'object' || options.narrow === null))) {
      throw new TypeError("SessionTokens needs `narrow`: how much narrower than the app's token a user's is, or 'inherit' for the same width");
    }
    this.ttl = options.ttlSeconds ?? 1_800;
    this.renewBefore = options.renewBeforeSeconds ?? 120;
    this.now = options.now ?? (() => Math.floor(Date.now() / 1000));
  }

  /** What a serializer or `console.log` shows: how many users hold a token, never one. */
  toJSON(): { users: number } {
    return { users: this.#held.size };
  }

  [Symbol.for('nodejs.util.inspect.custom')](): string {
    return `SessionTokens { users: ${this.#held.size} }`;
  }

  /** Whether the tokens are narrower than the app's by choice (not `'inherit'`). */
  get narrows(): boolean {
    return this.options.narrow !== 'inherit';
  }

  /**
   * The user's token: the one kept while it has more than `renewBeforeSeconds` left, else a new one. Calls that
   * find it nearly out at once make one new token between them, not one each (each new one is counted in the
   * user's `session_tokens_per_user` and the token's minute).
   */
  get(endUser: string): Promise<SessionTokenResponse> {
    return this.next(endUser, (token) => token.expires_at - this.now() > this.renewBefore);
  }

  /**
   * A new token for the user in place of `refused`, which the server would not take (401: it ended, was revoked,
   * or was made under a key since replaced). Calls refused under the same token at once make one new token
   * between them; one refused under a token that is not kept any more gets the one kept now.
   */
  renew(endUser: string, refused: string): Promise<SessionTokenResponse> {
    return this.next(endUser, (token) => token.token !== refused);
  }

  /** The chat server, under the user's token. */
  async clientFor(endUser: string): Promise<ChatClient> {
    return this.client.withToken((await this.get(endUser)).token);
  }

  /** The user's token is not kept here any more (the other users' are): the next `get` makes a new one. */
  forget(endUser: string): void {
    this.#held.delete(endUser);
  }

  /**
   * Revokes every short token of the user, at the server (`DELETE /v1/session-tokens?end_user=`) and here: a
   * sign-out, a user shut out. Its turns stop before their next step. The number the server revoked.
   *
   * It does not keep the user out: the next `get` (and `ChatBackend`, which makes a user's token anew when one is
   * refused) makes a new token. An app that shuts a user out stops asking for the user first. A token whose making
   * the server settled after the revocation (a call that was making one while this ran) is not revoked either.
   */
  async revoke(endUser: string): Promise<number> {
    // Forgotten first: no call reuses it while the server is asked. A call refused under one made meanwhile and revoked there makes another.
    this.#held.delete(endUser);
    return (await this.client.revokeSessionTokens(endUser)).revoked;
  }

  /** Revokes one short token by the `id` it was made with (one the app handed a screen), and forgets it here if it is the one kept. Whether there was one. */
  async revokeOne(id: string): Promise<boolean> {
    for (const [user, held] of [...this.#held]) {
      if ((await held.catch(() => undefined))?.id === id && this.#held.get(user) === held) this.#held.delete(user);
    }
    try {
      return (await this.client.revokeSessionToken(id)).revoked > 0;
    } catch (error) {
      if (isChatServerError(error) && error.code === 'session_token_not_found') return false;
      throw error;
    }
  }

  /**
   * The user's token, kept while `keep` says so, else a new one. The check and the making are one step: of the
   * calls that waited on one kept token, the first to find it unfit makes the new one, and the others take that.
   */
  private next(endUser: string, keep: (token: SessionTokenResponse) => boolean): Promise<SessionTokenResponse> {
    const held = this.#held.get(endUser);
    if (!held) return this.make(endUser);
    return held.then((token) => {
      const now = this.#held.get(endUser);
      // Another call has made it anew (or forgotten it) meanwhile.
      if (now !== held) return now ?? this.make(endUser);
      return keep(token) ? token : this.make(endUser);
    });
  }

  private make(endUser: string): Promise<SessionTokenResponse> {
    const made = this.client.createSessionToken({
      end_user: endUser,
      ttl_seconds: this.ttl,
      ...(this.options.narrow === 'inherit' ? {} : { narrow: this.options.narrow }),
    });
    this.#held.set(endUser, made);
    // A failed call is not kept: the next one asks again.
    made.catch(() => {
      if (this.#held.get(endUser) === made) this.#held.delete(endUser);
    });
    // The tokens of users who have gone are not kept for ever.
    if (this.#held.size > 1_000) void this.prune();
    return made;
  }

  private async prune(): Promise<void> {
    for (const [user, token] of [...this.#held]) {
      const made = await token.catch(() => undefined);
      if ((!made || made.expires_at <= this.now()) && this.#held.get(user) === token) this.#held.delete(user);
    }
  }
}
