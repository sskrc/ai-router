import React from 'react';
import { useTranslation } from 'react-i18next';
import { KeyRound } from 'lucide-react';
import SelectMenu from '../../../components/SelectMenu';
import type { SelectMenuOption } from '../../../components/SelectMenu';
import GroupPicker from './GroupPicker';
import RowField from '../../../components/RowField';
import type { RowEditorProps } from './rowEditor';
import styles from './ConnectionFields.module.css';

/** How a row's key travels, where it is not `Authorization: Bearer` with nothing in its place when empty. */
const KEY_HINTS: Record<string, string> = {
    openai: 'rowEditor.apiKey.hintOpenAi',
    anthropic: 'rowEditor.apiKey.hintAnthropic',
};

/**
 * The engines that speak an API of their own, on another machine of the
 * operator's network (new-backends-2026-11-15.md): their key goes as
 * `X-API-Key`, and a row's URL is a private address (the router refuses a public one).
 */
const OWN_API_FAMILIES: ReadonlySet<string> = new Set(['tts-wrapper', 'triposr', 'hyperflow']);

/**
 * Where the row runs: service, group, url, key. The service list comes from
 * the kinds table, with what each one does as its second line. The fields go
 * into the block's grid (RowBlock), so this draws no box of its own. Every
 * row has a key, whatever its service: the one the server at its URL asks
 * for, sent there only (ai-backend-api-keys-2026-10-28.md).
 */
const ConnectionFields: React.FC<RowEditorProps & {
    serviceOptions: SelectMenuOption[];
    groups: { name: string; members: number[] }[];
    describeGroup: (name: string) => string;
    onServiceChange: (service: string) => void;
}> = ({ row, kind, disabled, idPrefix, onPatch, serviceOptions, groups, describeGroup, onServiceChange }) => {
    const { t } = useTranslation();
    const id = (field: string) => `${idPrefix}-${field}`;
    const ownApi = OWN_API_FAMILIES.has(kind?.family ?? '');
    // The embedding service is guarded by the loopback owner check, not a key: the router
    // drops the key of a row at an address of ours (embedding-not-resident-2026-11-15.md).
    const embedding = kind?.family === 'embedding';
    return (
        <>
            <RowField label={t('rowEditor.fields.service')} htmlFor={id('service')}>
                <SelectMenu id={id('service')} value={row.service} options={serviceOptions} disabled={disabled} onChange={onServiceChange} />
            </RowField>
            <RowField label={t('rowEditor.fields.group')} htmlFor={id('group')} hint={t('rowEditor.group.hint')}>
                <GroupPicker id={id('group')} value={row.group} groups={groups} describe={describeGroup} disabled={disabled}
                    onChange={(group) => onPatch({ group })} />
            </RowField>
            <RowField wide label={t('rowEditor.fields.url')} htmlFor={id('url')} hint={ownApi ? t('rowEditor.url.hintPrivate') : undefined}>
                <input id={id('url')} type="text" className="glass-input" disabled={disabled}
                    value={row.url} placeholder={kind?.url_example}
                    onChange={(e) => onPatch({ url: e.target.value })} />
            </RowField>
            <RowField wide label={<span className={styles.keyLabel}><KeyRound size={12} aria-hidden="true" /> {t('rowEditor.fields.apiKey')}</span>}
                htmlFor={id('key')} hint={t(embedding ? 'rowEditor.apiKey.hintEmbedding' : ownApi ? 'rowEditor.apiKey.hintXApiKey' : KEY_HINTS[kind?.service ?? ''] ?? 'rowEditor.apiKey.hint')}>
                <input id={id('key')} type="password" autoComplete="off" className="glass-input" disabled={disabled}
                    value={row.api_key || ''}
                    // The router sends a key that is set as '' (saved as shown, it is kept).
                    placeholder={row.api_key === '' ? t('rowEditor.apiKey.configured') : t('rowEditor.apiKey.placeholder')}
                    onChange={(e) => onPatch(e.target.value ? { api_key: e.target.value } : {}, e.target.value ? [] : ['api_key'])} />
            </RowField>
        </>
    );
};

export default ConnectionFields;
