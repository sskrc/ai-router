import { changeService, hostOf } from './endpointRows';
import type { ServiceChangeNotice } from './endpointRows';
import { SERVICE_KINDS, kindOf } from './kinds';
import type { AiServiceKind, BackendRow } from './kinds';
import type { Bundle, DiscoverRequest, DiscoveredModel, RowStatus, TokenRow } from '../../../api/types';
import type { AdminApiError } from '../../../api/client';

/**
 * What the backends screen does with the rows once it speaks of servers (admin-redesign-benchmark-multimodel-2026-11-16.md,
 * J1): a server is the rows of a chat kind that share the kind, the URL and the key; each row of it is one model.
 * The router still holds one row per model, so everything here is a plain function from rows to rows, and the
 * components only draw the answer.
 */

/** A server: the rows (by index into the table) that are one kind at one address with one key. */
export interface Server {
    /** The form's handle on it: the id of its first row, which stays while the others come and go. */
    key: string;
    service: string;
    llm: boolean;
    indices: number[];
}

/** The kinds a model list can be fetched for (`POST /admin/models/discover`'s `service`). */
export const DISCOVERABLE: readonly NonNullable<DiscoverRequest['service']>[] = ['openai', 'anthropic', 'strata', 'ollama'];

export const isDiscoverable = (service: string): service is NonNullable<DiscoverRequest['service']> => (DISCOVERABLE as readonly string[]).includes(service);

/** Whether the kind serves models, so that a row of it is one model of a server. */
export const isLlm = (service: string, kinds: readonly AiServiceKind[] = SERVICE_KINDS): boolean => kindOf(kinds, service)?.family === 'llm';

/** Same address however it is written at its end. */
export const normalUrl = (url: string): string => url.trim().replace(/\/+$/, '');

/**
 * Whether an address is on this machine or the operator's own network (a loopback, a private range, a `.local`
 * name): there a key is usually not asked for. Anything else is taken as a public service, which asks for one.
 * A guess from the text alone, as the router's own (`row_reach`): it only decides which sentence the form shows.
 */
export function isLocalAddress(url: string): boolean {
    let host: string;
    try {
        host = new URL(url.trim()).hostname.toLowerCase();
    } catch {
        return false;
    }
    host = host.replace(/^\[|\]$/g, '');
    if (host === 'localhost' || host.endsWith('.local') || host.endsWith('.lan') || host.endsWith('.internal') || host === '::1') return true;
    if (/^fe[89ab][0-9a-f]:/.test(host) || /^f[cd][0-9a-f]{2}:/.test(host)) return true;
    const v4 = /^(\d{1,3})\.(\d{1,3})\.\d{1,3}\.\d{1,3}$/.exec(host);
    if (!v4) return !host.includes('.') && !host.includes(':');
    const [a, b] = [Number(v4[1]), Number(v4[2])];
    return a === 10 || a === 127 || (a === 192 && b === 168) || (a === 172 && b >= 16 && b <= 31) || (a === 169 && b === 254) || (a === 100 && b >= 64 && b <= 127);
}

/** Whether a row has no key, has one the router holds (shown as `""`), or has one typed now. */
export type KeyState = 'none' | 'saved' | 'typed';

export const keyStateOf = (row: BackendRow): KeyState => (row.api_key === undefined ? 'none' : row.api_key === '' ? 'saved' : 'typed');

const sameKey = (a: BackendRow, b: BackendRow): boolean => keyStateOf(a) === keyStateOf(b) && (keyStateOf(a) !== 'typed' || a.api_key === b.api_key);

/**
 * The servers the rows make, in the order their first row appears. A chat row joins the server of an earlier row
 * of the same kind, address and key (a key the router holds is one key, a key typed is the same only when typed the
 * same); a row of any other kind is a server of its own, with no models.
 */
export function serversOf(rows: readonly BackendRow[], kinds: readonly AiServiceKind[] = SERVICE_KINDS): Server[] {
    const servers: Server[] = [];
    rows.forEach((row, index) => {
        const llm = isLlm(row.service, kinds);
        const home = llm
            ? servers.find((server) => server.llm && server.service === row.service
                && normalUrl(rows[server.indices[0]].url) === normalUrl(row.url) && sameKey(rows[server.indices[0]], row))
            : undefined;
        if (home) home.indices.push(index);
        else servers.push({ key: row.id ?? `${row.service}|${row.url}|${index}`, service: row.service, llm, indices: [index] });
    });
    return servers;
}

/** The rows of a server. */
export const rowsOf = (rows: readonly BackendRow[], server: Server): BackendRow[] => server.indices.map((index) => rows[index]);

/** The fields a new model row takes from its server. */
export function commonOf(row: BackendRow): BackendRow {
    const common: BackendRow = { service: row.service, url: row.url, group: row.group };
    if (row.api_key !== undefined) common.api_key = row.api_key;
    if (row.router_mode !== undefined) common.router_mode = row.router_mode;
    return common;
}

/** The table with `patch` written to every row of the server and `drop` taken out of each (a common field changed). */
export function patchServer(rows: readonly BackendRow[], server: Server, patch: Partial<BackendRow>, drop: readonly (keyof BackendRow)[] = []): BackendRow[] {
    const at = new Set(server.indices);
    return rows.map((row, index) => {
        if (!at.has(index)) return row;
        const merged: BackendRow = { ...row, ...patch };
        for (const field of drop) delete merged[field];
        return merged;
    });
}

/** Whether the rows of a server disagree on a common field (it was set apart row by row before the server was one card). */
export const isMixed = (rows: readonly BackendRow[], server: Server, field: keyof BackendRow): boolean => {
    const first = JSON.stringify(rows[server.indices[0]]?.[field]);
    return server.indices.some((index) => JSON.stringify(rows[index][field]) !== first);
};

/** A new row of a server's model: the common fields of the server's first row, a fresh id and the model. */
export function modelRow(template: BackendRow, model: string, id: string): BackendRow {
    return { ...commonOf(template), id, model };
}

/** The models a server's rows name, in the table's order (a row with none is not a model). */
export const modelsOf = (rows: readonly BackendRow[], server: Server): string[] => rowsOf(rows, server).flatMap((row) => (row.model ? [row.model] : []));

/**
 * The table after the models of `server` are set to `selected`: a row whose model is no longer chosen is taken
 * out, a chosen model without a row gets one (the common fields of the server, a fresh id) after the server's last
 * row, and the rows kept are not touched. A row with no model is not in the list, so it stays.
 */
export function applySelection(rows: readonly BackendRow[], server: Server, selected: ReadonlySet<string>, newId: (model: string) => string): BackendRow[] {
    const mine = new Set(server.indices);
    const have = new Set(modelsOf(rows, server));
    const added = [...selected].filter((model) => !have.has(model)).map((model) => modelRow(rows[server.indices[0]], model, newId(model)));
    const last = server.indices[server.indices.length - 1];
    const next: BackendRow[] = [];
    rows.forEach((row, index) => {
        if (!mine.has(index) || !row.model || selected.has(row.model)) next.push(row);
        if (index === last) next.push(...added);
    });
    return next;
}

/** The rows of a new server: one per model, each with the common fields typed once. */
export const newServerRows = (common: BackendRow, models: readonly string[], newId: (model: string) => string): BackendRow[] => models.map((model) => modelRow(common, model, newId(model)));

/** The longest id the router takes (`endpoints::MAX_ID_CHARS`). */
export const MAX_ID_CHARS = 64;

/** Whether a name can be a row's id, which is its name in the API: as the router's `is_usable_id`. */
export const isUsableId = (id: string): boolean => id.length > 0 && id.length <= MAX_ID_CHARS && /^[A-Za-z0-9._:-]+$/.test(id);

/**
 * A row's name in the API made from a model's name (or a kind's, for a row with no model): each run of characters
 * an id does not take is one `-` (`Qwen/Qwen3-8B` is `Qwen-Qwen3-8B`), and the ends lose their `-` and `.`
 * (readable-row-ids-2026-11-24.md). Never empty: `model` stands for a name with nothing left.
 */
export function idOf(name: string): string {
    const cut = name.trim().replace(/[^A-Za-z0-9._:-]+/g, '-').replace(/^[-.]+|[-.]+$/g, '').slice(0, MAX_ID_CHARS).replace(/[-.]+$/, '');
    return cut || 'model';
}

/**
 * The ids of new rows, one name at a time: the name's own id (`idOf`), or, when a row or a bundle has it (or a row
 * made before by the same maker), the id with the GPU group after it, then with `-2`, `-3`, ... The router refuses a
 * table whose ids repeat, and a bundle's name is in the same space.
 */
export function idMaker(taken: Iterable<string>, group: string): (name: string) => string {
    const used = new Set(taken);
    const tail = idOf(group);
    return (name) => {
        const own = idOf(name);
        const fit = (head: string, end: string) => `${head.slice(0, MAX_ID_CHARS - end.length).replace(/[-.]+$/, '')}${end}`;
        const tries = [own, fit(own, `-${tail}`)];
        let id = tries.find((one) => !used.has(one));
        for (let n = 2; id === undefined; n += 1) {
            const one = fit(tries[1], `-${n}`);
            if (!used.has(one)) id = one;
        }
        used.add(id);
        return id;
    };
}

/**
 * The table with the row `from` named `to`: a draft after the router renamed the saved row
 * (`POST /admin/endpoints/rename`), so that saving it does not put the old id back (a row taken out and another
 * put in, which loses the key and the bundles).
 */
export const renameInRows = <T extends BackendRow>(rows: readonly T[], from: string, to: string): T[] => rows.map((row) => (row.id === from ? { ...row, id: to } : row));

/** The names a new row's id must not be: the table's ids and the bundles'. */
export const takenIds = (rows: readonly BackendRow[], bundleIds: readonly string[]): string[] => [...rows.flatMap((row) => (row.id ? [row.id] : [])), ...bundleIds];

/** What the checklist of a server's models shows for one model. */
export interface ModelItem {
    id: string;
    /** The server says it holds the model in memory; null when it does not say (or the model was typed). */
    loaded: boolean | null;
    /** `current`: a row of the table has it. */
    current: boolean;
    /** `listed`: the server's list has it. A current model not listed is one the server no longer shows. */
    listed: boolean;
    /** Typed by hand, not read from the server. */
    manual: boolean;
    /** What the server's list says of the model's window and images (model-facts-from-backend-2026-11-22.md). */
    context_length?: number;
    images?: boolean;
}

/**
 * The checklist: the models the server lists, the models the table has that the server does not list (they come
 * first, since they need a look), and the ones typed by hand. A model that is in the table and listed is one line.
 */
export function modelItems(listed: readonly DiscoveredModel[], current: readonly string[], typed: readonly string[] = []): ModelItem[] {
    const have = new Set(current);
    const known = new Set(listed.map((model) => model.id));
    const gone: ModelItem[] = current.filter((id, at) => !known.has(id) && current.indexOf(id) === at).map((id) => ({ id, loaded: null, current: true, listed: false, manual: false }));
    const server: ModelItem[] = listed.map((model) => ({
        id: model.id, loaded: model.loaded ?? null, current: have.has(model.id), listed: true, manual: false,
        ...(model.context_length !== undefined ? { context_length: model.context_length } : {}),
        ...(model.images !== undefined ? { images: model.images } : {}),
    }));
    const own: ModelItem[] = typed.filter((id) => !known.has(id) && !have.has(id)).map((id) => ({ id, loaded: null, current: false, listed: false, manual: true }));
    // Current and listed first among the server's, so the ones the table has stay on top of a long list.
    const kept = server.filter((item) => item.current);
    const other = server.filter((item) => !item.current);
    return [...gone, ...kept, ...other, ...own];
}

/** The items whose id holds every word of `query` (case does not matter). An empty query is all. */
export function filterModels<T extends { id: string }>(items: readonly T[], query: string): T[] {
    const words = query.toLowerCase().split(/\s+/).filter(Boolean);
    return words.length ? items.filter((item) => words.every((word) => item.id.toLowerCase().includes(word))) : [...items];
}

/** The ids typed in one line: split at commas and white space, none twice, none already known. */
export const typedModels = (text: string, known: Iterable<string> = []): string[] => {
    const have = new Set(known);
    return [...new Set(text.split(/[\s,、]+/).filter(Boolean))].filter((id) => !have.has(id));
};

/** `selected` with every id of `ids` in it (a select-all of what the search shows), or none of them (a clear). */
export const withAll = (selected: ReadonlySet<string>, ids: readonly string[], on: boolean): Set<string> => {
    const next = new Set(selected);
    for (const id of ids) {
        if (on) next.add(id);
        else next.delete(id);
    }
    return next;
};

/** What a model's row would be called by the screen: its own name, else its model. */
export const modelName = (row: BackendRow): string => row.label || row.model || '';

/**
 * What to ask `POST /admin/models/discover` for a server: its kind, address and the key typed now. A key the router
 * holds is not here; the saved row of the same kind and address stands for it (`row_id`), and the router sends
 * the key only when it finds the address unchanged. A server with no row saved yet has none to stand for it.
 */
export function discoverRequestFor(rows: readonly BackendRow[], server: Server, saved: readonly BackendRow[]): DiscoverRequest | undefined {
    if (!isDiscoverable(server.service)) return undefined;
    const first = rows[server.indices[0]];
    const url = first.url.trim();
    if (!url) return undefined;
    const request: DiscoverRequest = { service: server.service, url };
    if (first.api_key) {
        request.api_key = first.api_key;
        return request;
    }
    const stands = rowsOf(rows, server).find((row) => row.id && saved.some((one) => one.id === row.id && one.service === row.service && normalUrl(one.url) === normalUrl(row.url)));
    if (stands?.id) request.row_id = stands.id;
    return request;
}

/** The sentence a failed fetch of the list is worded by, from the router's code. */
export const DISCOVER_ERROR_CODES = ['invalid_url', 'discover_unreachable', 'discover_refused', 'discover_timeout', 'discover_unreadable'] as const;

export function discoverErrorKey(error: AdminApiError): string {
    if ((DISCOVER_ERROR_CODES as readonly string[]).includes(error.code)) return `admin.servers.discover.errors.${error.code}`;
    if (error.code === 'unreachable') return 'admin.servers.discover.errors.router_unreachable';
    if (error.code === 'admin_required' || error.code === 'invalid_token') return 'admin.servers.discover.errors.not_allowed';
    return 'admin.servers.discover.errors.other';
}

/**
 * The servers whose rows would lose the key: a row sent back as `""` keeps the key the router holds for its row of
 * that id at that address, or else takes the key of its server, the saved rows of the same kind at the same address
 * (`keep_keys`, key-follows-server-2026-11-25.md). A model added to a server whose key is saved needs nothing typed;
 * a server moved to another address has to be given the key again (a key goes to the address it was given for).
 */
export function serversNeedingKey(rows: readonly BackendRow[], servers: readonly Server[], saved: readonly BackendRow[]): Set<string> {
    const need = new Set<string>();
    for (const server of servers) {
        const lost = rowsOf(rows, server).some((row) => {
            if (row.api_key !== '') return false;
            const own = saved.some((one) => one.id !== undefined && one.id === row.id && normalUrl(one.url) === normalUrl(row.url));
            const serverHasKey = saved.some((one) => one.service === row.service && normalUrl(one.url) === normalUrl(row.url) && one.api_key === '');
            return !own && !serverHasKey;
        });
        if (lost) need.add(server.key);
    }
    return need;
}

/** Whether a row can be asked to let its model go: the router holds it as it is drawn, and the way exists. */
export function canUnloadRow(row: BackendRow, saved: readonly BackendRow[]): boolean {
    const before = saved.find((one) => one.id !== undefined && one.id === row.id);
    if (!before || !row.model) return false;
    const unloads = (one: BackendRow) => one.service === 'ollama' || one.service === 'strata' || (one.service === 'openai' && one.router_mode === true);
    return unloads(row) && unloads(before) && before.url === row.url && before.model === row.model && before.service === row.service;
}

/**
 * Whether a row's model can be tried (`POST /admin/models/check`, model-checks-2026-11-25.md): the router tries the
 * row as saved, so the row is saved with the kind, address, model and key it is drawn with.
 */
export function canCheckRow(row: BackendRow, saved: readonly BackendRow[]): boolean {
    const before = saved.find((one) => one.id !== undefined && one.id === row.id);
    return Boolean(before && row.model?.trim()) && before!.service === row.service && normalUrl(before!.url) === normalUrl(row.url)
        && before!.model === row.model && keyStateOf(row) !== 'typed';
}

/** The sentence a failed trial is worded by, from the router's code. */
export const CHECK_ERROR_CODES = ['check_failed', 'check_timeout', 'check_empty', 'check_unsaid', 'effort_needs_thinking', 'not_llm', 'not_found', 'model_busy', 'rows_busy'] as const;

export function checkErrorKey(error: AdminApiError): string {
    if ((CHECK_ERROR_CODES as readonly string[]).includes(error.code)) return `rowEditor.check.errors.${error.code}`;
    return discoverErrorKey(error);
}

/** The saved rows a table no longer has (by id). */
export const removedRows = (saved: readonly BackendRow[], rows: readonly BackendRow[]): BackendRow[] => {
    const left = new Set(rows.flatMap((row) => (row.id ? [row.id] : [])));
    return saved.filter((row) => row.id !== undefined && !left.has(row.id));
};

/** Where a row that is going away is still named. */
export interface RemovalReference {
    rowId: string;
    row: string;
    bundles: { id: string; label: string | null; emptied: boolean }[];
    tokens: { id: string; name: string }[];
}

/**
 * Who names the rows that are going away, so the screen can say so before the table is saved: a model set that
 * lists the row (and whether it is left with none), and a live token whose usage rules list the row's id. A
 * rule written as `*` names no row, so it is no reference.
 */
export function referencesOf(removed: readonly BackendRow[], bundles: readonly Bundle[], tokens: readonly TokenRow[]): RemovalReference[] {
    const gone = new Set(removed.flatMap((row) => (row.id ? [row.id] : [])));
    const found: RemovalReference[] = [];
    for (const row of removed) {
        const id = row.id;
        if (!id) continue;
        const reference: RemovalReference = {
            rowId: id,
            row: modelName(row) || row.service,
            bundles: bundles.filter((bundle) => bundle.members.includes(id)).map((bundle) => ({ id: bundle.id, label: bundle.label, emptied: bundle.members.every((member) => gone.has(member)) })),
            tokens: tokens.filter((token) => token.revoked_at === null && token.policy.models.includes(id)).map((token) => ({ id: token.id, name: token.name })),
        };
        if (reference.bundles.length || reference.tokens.length) found.push(reference);
    }
    return found;
}

/** The status of a server: the first of its rows the router has an answer for (the check is of the address, one for all of its rows). */
export function statusOfServer(rows: readonly BackendRow[], server: Server, statuses: ReadonlyMap<string, RowStatus>): RowStatus | undefined {
    for (const index of server.indices) {
        const id = rows[index].id;
        const status = id ? statuses.get(id) : undefined;
        if (status) return status;
    }
    return undefined;
}

/**
 * The table after a whole server changes kind: each of its rows takes the new kind (`changeService`: the fields the
 * kind does not have go, the notices say which). A kind that serves no models cannot keep one row per model, so
 * only the first row stays.
 */
export function changeServerKind(rows: readonly BackendRow[], server: Server, service: string, kinds: readonly AiServiceKind[] = SERVICE_KINDS): { rows: BackendRow[]; notices: ServiceChangeNotice[] } {
    const keep = isLlm(service, kinds) ? server.indices : server.indices.slice(0, 1);
    const notices: ServiceChangeNotice[] = [];
    const next: BackendRow[] = [];
    rows.forEach((row, index) => {
        if (!server.indices.includes(index)) {
            next.push(row);
        } else if (keep.includes(index)) {
            const changed = changeService(row, service, kinds);
            next.push(changed.row);
            for (const notice of changed.notices) {
                const same = notices.find((one) => one.kind === notice.kind);
                if (!same) notices.push(notice);
                else if (same.kind === 'fields_dropped' && notice.kind === 'fields_dropped') same.fields = [...new Set([...same.fields, ...notice.fields])];
            }
        }
    });
    return { rows: next, notices };
}

/** What the screen calls a server in a list of GPUs: its kind at its address. */
export const serverLabel = (row: BackendRow, kindLabel: string): string => `${kindLabel} @ ${hostOf(row.url) || '-'}`;

/**
 * The GPU a new server starts in: the kind's own, except for a chat server that a hosted API's kind suggests and
 * whose address is on our own network (a llama-server of ours), which belongs to a GPU, not to `cloud`.
 */
export function suggestedGroup(kind: AiServiceKind | undefined, url: string, groups: readonly { name: string }[]): string {
    const own = kind?.default_group ?? 'gpu1';
    if (own === 'cloud' && isLocalAddress(url)) return groups.find((group) => group.name !== 'cloud')?.name ?? 'gpu1';
    return own;
}

/** How the key travels, and who asks for one: the sentence under the key field. */
export const keyHintKey = (service: string, url: string): string => {
    if (service === 'openai') return isLocalAddress(url) ? 'rowEditor.apiKey.hintOpenAiLocal' : 'rowEditor.apiKey.hintOpenAiPublic';
    if (service === 'anthropic') return 'rowEditor.apiKey.hintAnthropic';
    if (service === 'strata') return 'rowEditor.apiKey.hintStrata';
    return 'rowEditor.apiKey.hint';
};

