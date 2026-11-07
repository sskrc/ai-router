// The short tokens are AI-Router's until the chat server makes them (C5, P2 of chat-product-split-2026-11-07.md): their types are the AI types'.
import type { Narrowing, SessionTokenResponse } from '@sskrc/ai-router-types/turn';
import type { AiRouterClient } from './client.js';

export interface SessionTokensOptions {
  /** How long a token lives. Default 30 minutes. */
  ttlSeconds?: number;
  /** A token with less than this left is made anew. Default 2 minutes. */
  renewBeforeSeconds?: number;
  /**
   * How much narrower than the app's own token a user's is: required, so that the width of what is given
   * out is a choice and not what happens when nothing is said. `'inherit'` is the app's own width (what
   * the router calls an empty `narrow`): use it only where the user may have all that the app's token
   * has. Whatever this says, a short token never reads the router's own state, never has the origins of
   * `cors_origins`, and skips confirmation as the app's token does unless `skip_confirmation: false` is
   * said here (say it for a token a screen holds).
   */
  narrow: Narrowing | 'inherit';
  /** The clock, in seconds since the epoch (tests). */
  now?: () => number;
}

/**
 * The short tokens of the users of an app (`POST /v1/session-tokens`): one for
 * each user, kept while it has time left. A user's token is what the user's
 * screen is given when it talks to AI-Router itself (the app's own token
 * never leaves the server), and what the server uses when it runs a turn for
 * the user, so the user's files and cards are the user's.
 */
export class SessionTokens {
  // `#`, not `private`: the tokens are in it, and a TypeScript `private` is an ordinary property at run time (RS-26).
  readonly #held = new Map<string, Promise<SessionTokenResponse>>();
  private readonly ttl: number;
  private readonly renewBefore: number;
  private readonly now: () => number;

  constructor(
    private readonly client: AiRouterClient,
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

  /** The user's token: the one kept while it has more than `renewBeforeSeconds` left, else a new one. */
  get(endUser: string): Promise<SessionTokenResponse> {
    const held = this.#held.get(endUser);
    if (held) {
      const reused = held.then((token) => (token.expires_at - this.now() > this.renewBefore ? token : undefined));
      return reused.then((token) => token ?? this.make(endUser));
    }
    return this.make(endUser);
  }

  /** The router, under the user's token. */
  async clientFor(endUser: string): Promise<AiRouterClient> {
    return this.client.withToken((await this.get(endUser)).token);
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
      if (!made || made.expires_at <= this.now()) this.#held.delete(user);
    }
  }
}
