import React from 'react';
import { useTranslation } from 'react-i18next';
import { KeyRound } from 'lucide-react';
import { ChevronDown } from 'lucide-react';
import { KindMark } from '../../../kinds/KindMark';
import GroupPicker from './GroupPicker';
import RowField from '../../../components/RowField';
import { isLocalAddress } from './serverModel';
import type { RowEditorProps } from './rowEditor';
import styles from './ConnectionFields.module.css';

/** How a row's key travels, where it is not `Authorization: Bearer` with nothing in its place when empty. */
const KEY_HINTS: Record<string, string> = {
    anthropic: 'rowEditor.apiKey.hintAnthropic',
    strata: 'rowEditor.apiKey.hintStrata',
};

/** What an OpenAI-compatible server's key is, said by where the server is: a public service asks for one, a server of ours seldom does. */
const openAiKeyHint = (url: string): string => (isLocalAddress(url) ? 'rowEditor.apiKey.hintOpenAiLocal' : 'rowEditor.apiKey.hintOpenAiPublic');

/**
 * The engines that speak an API of their own, on another machine of the
 * operator's network (new-backends-2026-11-15.md): their key goes as
 * `X-API-Key`, and a row's URL is a private address (the router refuses a public one).
 */
const OWN_API_FAMILIES: ReadonlySet<string> = new Set(['tts-wrapper', 'triposr', 'trellis2', 'hyperflow', 'haru-server']);

/**
 * Where the row runs: kind, GPU, url, key. The kind opens the picker of kinds (`src/kinds`), filed by what they
 * are for. The fields go
 * into the block's grid (RowBlock), so this draws no box of its own. Every
 * row has a key, whatever its service: the one the server at its URL asks
 * for, sent there only (ai-backend-api-keys-2026-10-28.md).
 */
const ConnectionFields: React.FC<RowEditorProps & {
    groups: { name: string; members: number[] }[];
    describeGroup: (name: string) => string;
    onChangeKind: () => void;
    /** The key the router holds would not follow the rows (a model added, the address changed): it has to be typed again. */
    keyNeeded?: boolean;
    /** The rows of the server do not agree on the GPU: this shows the first one's, and a change sets them all. */
    mixedGroup?: boolean;
}> = ({ row, kind, disabled, idPrefix, onPatch, groups, describeGroup, onChangeKind, keyNeeded = false, mixedGroup = false }) => {
    const { t } = useTranslation();
    const id = (field: string) => `${idPrefix}-${field}`;
    const ownApi = OWN_API_FAMILIES.has(kind?.family ?? '');
    // The embedding service is guarded by the loopback owner check, not a key: the router
    // drops the key of a row at an address of ours (embedding-not-resident-2026-11-15.md).
    const embedding = kind?.family === 'embedding';
    return (
        <>
            <RowField label={t('rowEditor.fields.service')} htmlFor={id('service')}>
                <button id={id('service')} type="button" className={`ui-select-trigger ${styles.kindButton}`} disabled={disabled} onClick={onChangeKind}
                    title={t('admin.kinds.picker.change')}>
                    <span className="ui-select-value">
                        <KindMark service={row.service} size={18} />
                        <span className="ui-text-ellipsis">{t(`admin.kinds.services.${row.service}.label`, row.service)}</span>
                    </span>
                    <ChevronDown size={18} className="ui-select-chevron" aria-hidden="true" />
                </button>
            </RowField>
            <RowField label={t('rowEditor.fields.group')} htmlFor={id('group')} hint={mixedGroup ? <>{t('rowEditor.group.hint')} <strong>{t('admin.servers.mixedGroup')}</strong></> : t('rowEditor.group.hint')}>
                <GroupPicker id={id('group')} value={row.group} groups={groups} describe={describeGroup} disabled={disabled}
                    onChange={(group) => onPatch({ group })} />
            </RowField>
            <RowField wide label={t('rowEditor.fields.url')} htmlFor={id('url')} hint={ownApi ? t('rowEditor.url.hintPrivate') : undefined}>
                <input id={id('url')} type="text" className="ui-input" disabled={disabled}
                    value={row.url} placeholder={kind?.url_example}
                    onChange={(e) => onPatch({ url: e.target.value })} />
            </RowField>
            <RowField wide label={<span className={styles.keyLabel}><KeyRound size={12} aria-hidden="true" /> {t('rowEditor.fields.apiKey')}</span>}
                htmlFor={id('key')} hint={<>
                    {t(embedding ? 'rowEditor.apiKey.hintEmbedding' : ownApi ? 'rowEditor.apiKey.hintXApiKey' : kind?.service === 'openai' ? openAiKeyHint(row.url) : KEY_HINTS[kind?.service ?? ''] ?? 'rowEditor.apiKey.hint')}
                    {keyNeeded && <strong className={styles.keyNeeded} role="alert"> {t('admin.servers.keyNeeded')}</strong>}
                </>}>
                <input id={id('key')} type="password" autoComplete="off" className="ui-input" disabled={disabled}
                    value={row.api_key || ''}
                    // The router sends a key that is set as '' (saved as shown, it is kept).
                    placeholder={row.api_key === '' ? t(keyNeeded ? 'admin.servers.keyNeededPlaceholder' : 'rowEditor.apiKey.configured') : t('rowEditor.apiKey.placeholder')}
                    onChange={(e) => onPatch(e.target.value ? { api_key: e.target.value } : {}, e.target.value ? [] : ['api_key'])} />
            </RowField>
        </>
    );
};

export default ConnectionFields;
