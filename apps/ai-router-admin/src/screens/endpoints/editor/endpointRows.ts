import { hasField, kindOf } from './kinds';
import type { AiServiceKind, BackendRow, RowField } from './kinds';

/**
 * The edits the AI backends screen makes to the rows, kept out of the components so each can be tested as a plain function.
 */

/**
 * Fields a row may carry besides service/url/group/key/id (every row has those): every `RowField`, written as the
 * keys of a record so that a field added to `RowField` cannot be left out here (issue-audit-fixes-2026-11-24.md).
 */
const OPTIONAL_FIELDS = Object.keys({
    model: true, label: true, temperature: true, context_length: true, images: true, thinking: true, thinking_level: true,
    thinking_levels: true, thinking_wire: true, max_parallel: true, max_images: true, max_image_side: true,
    max_duration: true, max_session_seconds: true, license_note: true, allowed_models: true, router_mode: true,
} satisfies Record<RowField, true>) as RowField[];

/** What changing a row's service did besides the service itself: the screen shows each one. */
export type ServiceChangeNotice =
    | { kind: 'group_moved'; from: string; to: string }
    | { kind: 'fields_dropped'; fields: RowField[] };

/**
 * The row after its service changes, and what else changed with it. The uses
 * are assigned the router's models, not these rows, so they do not follow.
 *
 * Today's form did the same silently (gpu1 -> cloud, keys and model fields
 * dropped); W asks for it to be visible, so the notices come back with it.
 */
export function changeService(
    row: BackendRow,
    service: string,
    kinds: readonly AiServiceKind[],
): { row: BackendRow; notices: ServiceChangeNotice[] } {
    const before = kindOf(kinds, row.service);
    const after = kindOf(kinds, service);
    const next: BackendRow = { ...row, service };
    const notices: ServiceChangeNotice[] = [];
    // A hosted API uses no local GPU: in a local group its every chat turn
    // would unload the local batch models.
    if (after?.default_group === 'cloud' && before?.default_group !== 'cloud' && row.group === 'gpu1') {
        next.group = 'cloud';
        notices.push({ kind: 'group_moved', from: row.group, to: 'cloud' });
    }
    const dropped = OPTIONAL_FIELDS.filter((field) => next[field] !== undefined && !hasField(after, field));
    for (const field of dropped) delete next[field];
    if (dropped.length) notices.push({ kind: 'fields_dropped', fields: dropped });
    return { row: next, notices };
}

/** The groups in the order their first row appears, each with its rows' indexes. */
export function groupsOf(rows: readonly BackendRow[]): { name: string; members: number[] }[] {
    const groups: { name: string; members: number[] }[] = [];
    rows.forEach((row, index) => {
        const name = row.group.trim();
        if (!name) return;
        const group = groups.find((g) => g.name === name);
        if (group) group.members.push(index);
        else groups.push({ name, members: [index] });
    });
    return groups;
}

/** The label the screen calls a row by: its own, its model, or its service. */
export const rowName = (row: BackendRow, serviceLabel: string): string => row.label || row.model || serviceLabel;

/** The host of a row's url, for the one-line summary (the full url is in the fields). */
export function hostOf(url: string): string {
    try {
        return new URL(url).host;
    } catch {
        return url;
    }
}
