import type { Narrowing, SessionTokenResponse } from '@rag-system/ai-types/turn';
import type { AiRouterClient } from './client.js';

export interface SessionTokensOptions {
  /** How long a token lives. Default 30 minutes. */
  ttlSeconds?: number;
  /** A token with less than this left is made anew. Default 2 minutes. */
  renewBeforeSeconds?: number;
  /** How much narrower than the app's own token a user's is. Left out: as wide as the app's. */
  narrow?: Narrowing;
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
  private readonly held = new Map<string, Promise<SessionTokenResponse>>();
  private readonly ttl: number;
  private readonly renewBefore: number;
  private readonly now: () => number;

  constructor(
    private readonly client: AiRouterClient,
    private readonly options: SessionTokensOptions = {},
  ) {
    this.ttl = options.ttlSeconds ?? 1_800;
    this.renewBefore = options.renewBeforeSeconds ?? 120;
    this.now = options.now ?? (() => Math.floor(Date.now() / 1000));
  }

  /** The user's token: the one kept while it has more than `renewBeforeSeconds` left, else a new one. */
  get(endUser: string): Promise<SessionTokenResponse> {
    const held = this.held.get(endUser);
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
      ...(this.options.narrow ? { narrow: this.options.narrow } : {}),
    });
    this.held.set(endUser, made);
    // A failed call is not kept: the next one asks again.
    made.catch(() => {
      if (this.held.get(endUser) === made) this.held.delete(endUser);
    });
    // The tokens of users who have gone are not kept for ever.
    if (this.held.size > 1_000) void this.prune();
    return made;
  }

  private async prune(): Promise<void> {
    for (const [user, token] of [...this.held]) {
      const made = await token.catch(() => undefined);
      if (!made || made.expires_at <= this.now()) this.held.delete(user);
    }
  }
}
