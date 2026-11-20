import React, { useState } from 'react';
import { useTranslation } from 'react-i18next';
import RowField from '../../../components/RowField';
import { hasField } from './kinds';
import { parseModelIds } from './modelIds';
import type { RowField as Field } from './kinds';
import type { RowEditorProps } from './rowEditor';

type NumberField = Extract<Field, 'max_images' | 'max_image_side' | 'max_duration' | 'max_session_seconds'>;

/**
 * The numbers a generator row is limited by. `empty` is what the backend uses
 * when the field is left out (`DEFAULT_MAX_*` in `core/src/config.rs`), shown
 * as the placeholder; the backend clamps what is typed, so `min` only keeps
 * the field from holding nonsense.
 */
const NUMBER_FIELDS: { field: NumberField; key: string; min: number; empty: number }[] = [
    { field: 'max_images', key: 'maxImages', min: 1, empty: 4 },
    { field: 'max_image_side', key: 'maxImageSide', min: 64, empty: 1024 },
    { field: 'max_duration', key: 'maxDuration', min: 1, empty: 120 },
    // A dialogue row's longest session: the backend's `DEFAULT_MAX_SESSION_SECONDS` (`core/src/config.rs`).
    { field: 'max_session_seconds', key: 'maxSessionSeconds', min: 1, empty: 1800 },
];

/**
 * A video row's longest clip is not a piece of music: another default and another sentence. The 6 is a copy of the
 * backend's `DEFAULT_MAX_VIDEO_SECONDS` (`core/src/config.rs`): change the two together.
 */
const VIDEO_MAX_DURATION = { hint: 'maxDurationVideo', empty: 6 };

/**
 * The models of a separation engine users may ask for, as ids in one line.
 * Left empty, the row serves the engine's first-listed model only (the
 * backend's rule, `AiEndpoint::permitted_models`). The line is kept as typed
 * while it is edited, so a comma just typed is not taken back.
 */
const AllowedModelsField: React.FC<RowEditorProps> = ({ row, disabled, idPrefix, onPatch }) => {
    const { t } = useTranslation();
    const saved = row.allowed_models?.join(', ') ?? '';
    const [draft, setDraft] = useState(saved);
    // The row changed under us (a reload, another row's card): follow it.
    const [seen, setSeen] = useState(saved);
    if (seen !== saved) {
        setSeen(saved);
        if (parseModelIds(draft).join(', ') !== saved) setDraft(saved);
    }
    return (
        <RowField wide label={t('rowEditor.fields.allowedModels')} htmlFor={`${idPrefix}-allowed-models`} hint={t('rowEditor.limits.allowedModels')}>
            <input id={`${idPrefix}-allowed-models`} type="text" className="ui-input" disabled={disabled}
                value={draft} placeholder={t('rowEditor.limits.allowedModelsPlaceholder')}
                onChange={(e) => {
                    setDraft(e.target.value);
                    const ids = parseModelIds(e.target.value);
                    onPatch(ids.length ? { allowed_models: ids } : {}, ids.length ? [] : ['allowed_models']);
                }} />
        </RowField>
    );
};

const LimitFields: React.FC<RowEditorProps> = (props) => {
    const { row, kind, disabled, idPrefix, onPatch } = props;
    const { t } = useTranslation();
    const id = (name: string) => `${idPrefix}-${name}`;
    return (
        <>
            {NUMBER_FIELDS.filter(({ field }) => hasField(kind, field)).map(({ field, key, min, empty }) => {
                const video = field === 'max_duration' && kind?.family === 'hyperflow';
                return (
                    <RowField key={field} label={t(`rowEditor.fields.${key}`)} htmlFor={id(key)} hint={t(`rowEditor.limits.${video ? VIDEO_MAX_DURATION.hint : key}`)}>
                        <input id={id(key)} type="number" min={min} step={1} className="ui-input" disabled={disabled}
                            value={row[field] ?? ''} placeholder={String(video ? VIDEO_MAX_DURATION.empty : empty)}
                            onChange={(e) => {
                                const n = Number.parseInt(e.target.value, 10);
                                const ok = Number.isFinite(n) && n >= min;
                                onPatch(ok ? { [field]: n } : {}, ok ? [] : [field]);
                            }} />
                    </RowField>
                );
            })}
            {hasField(kind, 'license_note') && (
                <RowField wide label={t('rowEditor.fields.licenseNote')} htmlFor={id('license')} hint={t('rowEditor.limits.licenseNote')}>
                    <input id={id('license')} type="text" className="ui-input" disabled={disabled}
                        value={row.license_note ?? ''} placeholder={t('rowEditor.limits.licensePlaceholder')}
                        onChange={(e) => onPatch(e.target.value ? { license_note: e.target.value } : {}, e.target.value ? [] : ['license_note'])} />
                </RowField>
            )}
            {hasField(kind, 'allowed_models') && <AllowedModelsField {...props} />}
        </>
    );
};

export default LimitFields;
