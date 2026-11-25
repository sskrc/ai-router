import type { TFunction } from 'i18next';
import type { SelectMenuOption } from '../../../components/SelectMenu';
import type { AiServiceKind, BackendRow } from './kinds';
import type { Checked, ServerSaid } from '../../../api/types';

/** What each block of a row's fields is handed. */
export interface RowEditorProps {
    row: BackendRow;
    kind: AiServiceKind | undefined;
    disabled: boolean;
    /** Prefix for the fields' ids, so each `<label htmlFor>` finds its own row's control. */
    idPrefix: string;
    /** Merge `patch` into the row and take the `drop` fields out of it. */
    onPatch: (patch: Partial<BackendRow>, drop?: (keyof BackendRow)[]) => void;
    /** What the row's server said of its model in the last round (an LLM row's), shown where the row leaves a field empty. */
    server?: ServerSaid | null;
    /** What was found when the model was tried (model-checks-2026-11-25.md), read before what the server said. */
    checked?: Checked | null;
}

/** A tri-state select's value for an optional boolean field. */
export const triState = (value: boolean | undefined): 'auto' | 'on' | 'off' => (value === undefined ? 'auto' : value ? 'on' : 'off');

/** The select of an optional boolean field: automatic, on, off. */
export const triOptions = (t: TFunction, key: 'images', autoLabel: string): SelectMenuOption<'auto' | 'on' | 'off'>[] => [
    { value: 'auto', label: autoLabel },
    { value: 'on', label: t(`rowEditor.${key}.on`) },
    { value: 'off', label: t(`rowEditor.${key}.off`) },
];
