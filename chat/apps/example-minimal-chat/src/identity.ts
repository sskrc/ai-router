import { createHmac, randomBytes, randomUUID, timingSafeEqual } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname } from 'node:path';

/**
 * Who the user is, for an app that has no login: an id the server made and signed. The cookie is
 * `<id>.<signature>`, the signature an HMAC of the id under a key only this server has, so a page
 * (or a person) cannot make itself the user of another's id, and an id the server did not make is not
 * anybody's. A real app has a login; what this shows is how to keep an identity that is not forged,
 * and how to keep a stranger from making users and requests without end
 * (ai-router-security-review-2026-11-01.md RS-25).
 */
export const cookieKey = (file: string, fromEnv?: string): Buffer => {
  if (fromEnv && fromEnv.length >= 16) return Buffer.from(fromEnv);
  try {
    return Buffer.from(readFileSync(file, 'utf8').trim(), 'hex');
  } catch {
    // Not made yet: made once, and kept so that the cookies outlive a restart.
    const key = randomBytes(32);
    mkdirSync(dirname(file), { recursive: true, mode: 0o700 });
    writeFileSync(file, key.toString('hex'), { mode: 0o600 });
    return key;
  }
};

const sign = (key: Buffer, id: string): string => createHmac('sha256', key).update(id).digest('base64url');

/** A new identity, as the value of the cookie. */
export const newIdentity = (key: Buffer): string => {
  const id = randomUUID();
  return `${id}.${sign(key, id)}`;
};

/** The id a cookie value carries, if the server signed it. */
export const identityOf = (key: Buffer, value: string | undefined): string | undefined => {
  const [id, signature, ...rest] = (value ?? '').split('.');
  if (!id || !signature || rest.length > 0 || !/^[A-Za-z0-9-]{8,64}$/.test(id)) return undefined;
  const expected = Buffer.from(sign(key, id));
  const given = Buffer.from(signature);
  return given.length === expected.length && timingSafeEqual(given, expected) ? id : undefined;
};

/** At most `most` of something in `windowMs`, by key: the rest are told to wait. */
export class RateLimit {
  private readonly held = new Map<string, number[]>();
  private readonly most: number;
  private readonly windowMs: number;

  // (No parameter properties: Node runs this file by taking its types out, which cannot rewrite them.)
  constructor(most: number, windowMs: number) {
    this.most = most;
    this.windowMs = windowMs;
  }

  /** Whether `key` may now (and, if so, it has used one). */
  allow(key: string, now = Date.now()): boolean {
    if (this.held.size > 10_000) {
      for (const [name, times] of this.held) if (times.every((time) => time <= now - this.windowMs)) this.held.delete(name);
    }
    const times = (this.held.get(key) ?? []).filter((time) => time > now - this.windowMs);
    if (times.length >= this.most) {
      this.held.set(key, times);
      return false;
    }
    times.push(now);
    this.held.set(key, times);
    return true;
  }
}
