import { AI_SERVICE_TRAITS } from '@sskrc/ai-router-types/aiSettings';
import type { AiEndpoint, RowField, ServiceTraits } from '@sskrc/ai-router-types/aiSettings';

/**
 * What each service of an endpoint row is: which fields its row carries and
 * which uses it can serve. The table is the backend's (`common::ai_backends`,
 * written into `aiSettings.generated.ts`, `@sskrc/ai-router-types`), so the screen never looks at a
 * service's name to decide what to draw; it reads the row of this table.
 */

export type { RowField };
export type AiServiceKind = ServiceTraits;
/** The row as the settings hold it. */
export type BackendRow = AiEndpoint;

export const SERVICE_KINDS: readonly AiServiceKind[] = AI_SERVICE_TRAITS;

export const kindOf = (kinds: readonly AiServiceKind[], service: string): AiServiceKind | undefined =>
    kinds.find((kind) => kind.service === service);

export const hasField = (kind: AiServiceKind | undefined, field: RowField): boolean => Boolean(kind?.fields.includes(field));

/** The fields of the "上限" block: limits, the engine's version and licence, the models users may ask a separation for. */
const LIMIT_FIELDS: readonly RowField[] = ['max_images', 'max_image_side', 'max_duration', 'max_session_seconds', 'license_note', 'allowed_models'];

/** Whether the service's row has any of them. */
export const hasLimitFields = (kind: AiServiceKind | undefined): boolean => LIMIT_FIELDS.some((field) => hasField(kind, field));
