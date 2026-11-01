import type { ChatModelOption } from './chatTypes';

/**
 * What the model menu lists: the endpoint table's rows, then the bundles an
 * admin made of rows that are the same model (ai-router-2026-11-01.md B2/F5).
 * An entry with no `kind` is a row.
 */
const isBundle = (model: ChatModelOption | undefined): boolean => model?.kind === 'bundle';

/** The rows and the bundles of the menu, each in the order the server gave them. */
export const splitModels = (models: readonly ChatModelOption[]): { rows: ChatModelOption[]; bundles: ChatModelOption[] } => ({
    rows: models.filter((model) => !isBundle(model)),
    bundles: models.filter(isBundle),
});

/** The window as the menu writes it: 32768 tokens is "32K". */
export const windowLabel = (tokens: number): string => `${Math.max(1, Math.round(tokens / 1024))}K`;

/**
 * What a bundle can do, the least of its members (the server computed it):
 * the capabilities a bundle's second line names. Only what is known to be
 * so is named; an unknown (`null`) is left out.
 */
export interface BundleCapabilities {
    images: boolean;
    thinking: boolean;
    /** Tokens, null where one member has none written. */
    window: number | null;
}

export const bundleCapabilities = (bundle: ChatModelOption): BundleCapabilities => ({
    images: bundle.images === true,
    thinking: bundle.thinking === 'toggle' || bundle.thinking === 'always' || bundle.thinking_levels.length > 0,
    window: bundle.context_length,
});

/**
 * The row that answered, as the message names it. Only a conversation on a
 * bundle names it: on a row the answering row is the one in the menu's chip,
 * and a line under every message would only repeat it. A row that is not in
 * the menu now (its server is down, or it was removed) is named by its id.
 */
export const answeringRowLabel = (
    models: readonly ChatModelOption[],
    active: ChatModelOption | undefined,
    rowId: string | undefined,
): string | undefined => {
    if (!rowId || !isBundle(active)) return undefined;
    return models.find((model) => model.id === rowId && !isBundle(model))?.label ?? rowId;
};
