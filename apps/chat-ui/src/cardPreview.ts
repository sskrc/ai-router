/**
 * What an approval card draws, as plain functions: the card an operation
 * carries (ai-router-2026-11-01.md F4), and the values of an app's JSON
 * preview that are not shown.
 */

import type { ApprovalCard, CardFormat, CardPreview } from '@sskrc/ai-router-types/hostTools';
import type { PendingOperation } from './chatTypes';

type Json = Record<string, unknown>;

const record = (value: unknown): Json => (value && typeof value === 'object' && !Array.isArray(value) ? value as Json : {});
const text = (value: unknown): string => (typeof value === 'string' ? value : '');

/** The server's kind of an operation made of an app's tool (`HOST_TOOL_KIND` in `ai_chat/host_tools.rs`). */
export const HOST_TOOL_KIND = 'host_tool';

const FORMATS: ReadonlySet<string> = new Set<CardFormat>(['diff', 'markdown', 'json', 'text']);

const previewOf = (value: unknown): CardPreview | undefined => {
    const preview = record(value);
    return FORMATS.has(text(preview.format)) && typeof preview.body === 'string' && preview.body.trim()
        ? { format: preview.format as CardFormat, body: preview.body }
        : undefined;
};

/**
 * The card of an operation, in the one shape every app's card has. An app's
 * card (`host_tool`) carries it as `card`. The operations the server made
 * itself before there was one (an edit, a delete, an MCP call) have a summary
 * and a diff or the arguments under `preview`, and are made into one, so a
 * kind nobody registered a way to draw is still drawn.
 */
export const cardOf = (operation: PendingOperation | undefined, fallbackSummary = ''): ApprovalCard => {
    const own = record(operation?.card);
    if (typeof own.title === 'string' && typeof own.summary === 'string') {
        return {
            title: own.title,
            summary: own.summary,
            preview: previewOf(own.preview),
            approval_key: text(own.approval_key) || undefined,
            kind: text(own.kind) || undefined,
            fields: own.fields,
        };
    }
    const preview = record(operation?.preview);
    return {
        title: '',
        summary: text(preview.summary) || fallbackSummary,
        preview: previewOf({ format: 'diff', body: preview.diff }) ?? previewOf({ format: 'json', body: preview.arguments }),
        approval_key: text(operation?.approval_key) || undefined,
        kind: text(operation?.kind) || undefined,
    };
};

/**
 * What draws an operation's card: the app's own kind of an app's card, else
 * the operation's kind (an edit, a move: the server's own kinds). `undefined`
 * for an app's card with no kind of its own.
 */
export const cardKindOf = (operation: PendingOperation | undefined): string | undefined => {
    if (operation?.kind !== HOST_TOOL_KIND) return text(operation?.kind) || undefined;
    return text(record(operation.card).kind) || undefined;
};

/** The lines a unified diff adds and removes (its file headers are neither). */
export const diffLineCounts = (diff: string): { added: number; removed: number } => {
    let added = 0;
    let removed = 0;
    for (const line of diff.split('\n')) {
        if (line.startsWith('+') && !line.startsWith('+++')) added += 1;
        else if (line.startsWith('-') && !line.startsWith('---')) removed += 1;
    }
    return { added, removed };
};

/**
 * Key names whose values a card does not show: the same words the server
 * uses for an MCP call's card (`is_secret_key` in `ai_chat/mcp.rs`, kept the
 * same by `cardPreview.test.ts`).
 */
export const SECRET_KEY_WORDS: readonly string[] = [
    'secret',
    'token',
    'password',
    'passwd',
    'api_key',
    'apikey',
    'api-key',
    'authorization',
    'cookie',
    'session',
    'credential',
    'client_secret',
];

export const isSecretKey = (key: string): boolean => {
    const lower = key.toLowerCase();
    return SECRET_KEY_WORDS.some((word) => lower.includes(word));
};

/** A value the server (or an earlier pass) already hid: `[伏せ字: N 文字]`. */
const HIDDEN_VALUE = /^\[(伏せ字: \d+ 文字|hidden: \d+ chars)\]$/;

/**
 * An app's JSON preview with the values of secret-looking keys hidden, their
 * length shown (so a large value under such a key still stands out), as an
 * MCP call's card has always been. `hidden(count)` says it in the screen's
 * language. A body that is not JSON, or has no such key, is left as it is.
 */
export const maskedJson = (body: string, hidden: (count: number) => string): string => {
    let parsed: unknown;
    try {
        parsed = JSON.parse(body);
    } catch {
        return body;
    }
    let changed = false;
    const mask = (value: unknown): unknown => {
        if (Array.isArray(value)) return value.map(mask);
        if (value && typeof value === 'object') {
            return Object.fromEntries(Object.entries(value).map(([key, inner]) => {
                if (!isSecretKey(key)) return [key, mask(inner)];
                if (typeof inner === 'string' && HIDDEN_VALUE.test(inner)) return [key, inner];
                changed = true;
                const length = typeof inner === 'string' ? [...inner].length : [...JSON.stringify(inner)].length;
                return [key, hidden(length)];
            }));
        }
        return value;
    };
    const masked = mask(parsed);
    return changed ? JSON.stringify(masked, null, 2) : body;
};
