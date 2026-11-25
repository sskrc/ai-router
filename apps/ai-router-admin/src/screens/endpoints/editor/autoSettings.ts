import type { ThinkingLevel, ThinkingSupport, ThinkingWire } from '@sskrc/ai-router-types/aiSettings';
import type { Checked, ModelCheckPart, ServerSaid } from '../../../api/types';
import { hasField } from './kinds';
import type { AiServiceKind, BackendRow } from './kinds';

/**
 * The model pane's one "auto" press (model-checks-2026-11-25.md): the router tries the model part by part
 * (`POST /admin/models/check`), and what it found is written to the fields the trial decides. The row stands as
 * fetched while those fields hold what was found (or are left empty, which reads it); a field changed by hand
 * makes it "changed".
 */

/** The fields a trial decides. */
export const AUTO_FIELDS = ['thinking', 'thinking_wire', 'thinking_levels', 'images', 'context_length'] as const;
export type AutoField = (typeof AUTO_FIELDS)[number];

/** What the trials found, field by field; a field is here only when its part was tried. `null` is "left empty". */
export interface AutoTargets {
    thinking?: ThinkingSupport;
    thinking_wire?: ThinkingWire | null;
    thinking_levels?: ThinkingLevel[] | null;
    images?: boolean;
    context_length?: number;
}

/** The parts the kind's fields are tried by, in the order they are tried (the depths after the thinking). */
export function autoParts(kind: AiServiceKind | undefined): ModelCheckPart[] {
    const parts: ModelCheckPart[] = [];
    if (hasField(kind, 'thinking')) parts.push('thinking');
    if (hasField(kind, 'thinking_levels')) parts.push('effort');
    if (hasField(kind, 'images')) parts.push('images');
    if (hasField(kind, 'context_length')) parts.push('context');
    return parts;
}

/**
 * The values the trials set. An Ollama's window is not one: it is the `num_ctx` the router asks of it, and a row
 * that states one asks for that instead. Nor are the depths of a server that lists them now (`server.thinking_levels`,
 * sskrc/ai-router#20): the field is left empty, so that the router reads the server's list as it stands.
 */
export function autoTargets(row: BackendRow, kind: AiServiceKind | undefined, checked: Checked | null | undefined, server?: ServerSaid | null): AutoTargets {
    const targets: AutoTargets = {};
    const thinking = checked?.thinking;
    if (thinking && hasField(kind, 'thinking')) targets.thinking = thinking.support;
    if (thinking && hasField(kind, 'thinking_wire')) targets.thinking_wire = thinking.wire;
    if (thinking && hasField(kind, 'thinking_levels')) {
        const levels = thinking.support === 'none' || server?.thinking_levels?.length ? [] : checked?.effort?.levels;
        if (levels !== undefined) targets.thinking_levels = levels.length ? levels : null;
    }
    if (checked?.images && hasField(kind, 'images')) targets.images = checked.images.supported;
    if (checked?.context && hasField(kind, 'context_length') && row.service !== 'ollama') targets.context_length = checked.context.tokens;
    return targets;
}

/** The patch that writes the targets to a row, and the fields it empties. */
export function autoPatch(targets: AutoTargets): { patch: Partial<BackendRow>; drop: AutoField[] } {
    const patch: Partial<BackendRow> = {};
    const drop: AutoField[] = [];
    for (const field of AUTO_FIELDS) {
        if (!(field in targets)) continue;
        const value = targets[field];
        if (value === null || value === undefined) drop.push(field);
        else Object.assign(patch, { [field]: value });
    }
    return { patch, drop };
}

const same = (a: unknown, b: unknown): boolean => JSON.stringify(a) === JSON.stringify(b);

/** Whether a field holds what the trial found: the value, or left empty (the router then reads what was found). */
export function holdsTarget(row: BackendRow, field: AutoField, targets: AutoTargets): boolean {
    if (!(field in targets)) return true;
    const written = row[field];
    const value = targets[field];
    return written === undefined || ((value === null || value === undefined) ? false : same(written, value));
}

/** The parts a row must have been tried by to stand as fetched. */
function neededParts(row: BackendRow, kind: AiServiceKind | undefined, checked: Checked | null | undefined): ModelCheckPart[] {
    return autoParts(kind).filter((part) => {
        if (part === 'effort') {
            // A model that does not think, or a way of telling it that carries no depth, has no depth to try.
            const support = checked?.thinking?.support;
            const wire = row.thinking_wire ?? checked?.thinking?.wire;
            return support !== 'none' && wire !== 'chat_template_kwargs';
        }
        return !(part === 'context' && row.service === 'ollama');
    });
}

const checkedAt = (checked: Checked, part: ModelCheckPart): number | undefined =>
    part === 'thinking' ? checked.thinking?.checked_at : part === 'effort' ? checked.effort?.checked_at ?? undefined
        : part === 'images' ? checked.images?.checked_at : checked.context?.checked_at;

/** Where the row stands: never fetched (or a part missing), fetched as it is, or changed by hand since. */
export type AutoStatus = { state: 'never' } | { state: 'fetched' | 'changed'; at: number };

export function autoStatus(row: BackendRow, kind: AiServiceKind | undefined, checked: Checked | null | undefined, server?: ServerSaid | null): AutoStatus {
    if (!checked) return { state: 'never' };
    const times = neededParts(row, kind, checked).map((part) => checkedAt(checked, part));
    if (times.length === 0 || times.some((at) => at === undefined)) return { state: 'never' };
    const at = Math.max(...(times as number[]));
    const targets = autoTargets(row, kind, checked, server);
    return { state: AUTO_FIELDS.every((field) => holdsTarget(row, field, targets)) ? 'fetched' : 'changed', at };
}
