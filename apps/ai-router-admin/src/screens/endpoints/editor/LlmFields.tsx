import React, { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Download, LoaderCircle, TriangleAlert } from 'lucide-react';
import SelectMenu from '../../../components/SelectMenu';
import type { SelectMenuOption } from '../../../components/SelectMenu';
import RowField from '../../../components/RowField';
import { hasField } from './kinds';
import type { ThinkingLevel, ThinkingSupport, ThinkingWire } from '@sskrc/ai-router-types/aiSettings';
import { triOptions, triState } from './rowEditor';
import type { RowEditorProps } from './rowEditor';
import { discoverErrorKey } from './serverModel';
import type { AskState } from './useDiscover';
import type { ModelFactsAnswer } from '../../../api/types';
import styles from './LlmFields.module.css';

/**
 * Where a field's value comes from (model-facts-from-backend-2026-11-22.md): the server, where the row leaves the
 * field empty and the server says it; the admin, where the row has it, which wins over the server, with the way
 * back to the server's value. Nothing where neither says.
 */
const Source: React.FC<{ written: boolean; said: string | null; disabled: boolean; onReset: () => void }> = ({ written, said, disabled, onReset }) => {
    const { t } = useTranslation();
    if (!written && said === null) return null;
    if (!written) return <span className={styles.source}><span className={styles.fromServer}>{t('rowEditor.source.server')}</span></span>;
    return (
        <span className={styles.source}>
            <span className={styles.byAdmin}>{t('rowEditor.source.admin')}</span>
            {said !== null && (
                <>
                    <span>{t('rowEditor.source.serverSays', { value: said })}</span>
                    <button type="button" className={styles.reset} disabled={disabled} onClick={onReset}>{t('rowEditor.source.reset')}</button>
                </>
            )}
        </span>
    );
};

/**
 * Asking the server of the model now, on a press (model-thinking-fetch-2026-11-25.md): the liveness round hears a
 * row only once it is saved, and a minute later. The answer is what the row's `server` shows until the row's server,
 * key or model changes; it is not written to the row.
 */
export interface FactsFetch {
    /** The server can be asked: it has an address, the kind lists models, and the row names a model. */
    ready: boolean;
    /** The question for the row as it stands now (`idle` where the last was asked of another server or model). */
    state: AskState<ModelFactsAnswer>;
    run: () => void;
}

/** The press and what came of it, under the thinking field. */
const FetchLine: React.FC<{ fetch: FactsFetch; disabled: boolean }> = ({ fetch, disabled }) => {
    const { t } = useTranslation();
    const { state } = fetch;
    const answer = state.phase === 'done' ? state.answer : undefined;
    return (
        <div className={styles.fetch}>
            <button type="button" className="ui-outline-action" disabled={disabled || !fetch.ready || state.phase === 'loading'} onClick={fetch.run}>
                <Download size={14} aria-hidden="true" /> {t('rowEditor.fetch.button')}
            </button>
            {!fetch.ready && <span className="ui-field-hint">{t('rowEditor.fetch.needServer')}</span>}
            {state.phase === 'loading' && (
                <span className={styles.fetchNote} role="status"><LoaderCircle size={14} className={styles.spin} aria-hidden="true" /> {t('rowEditor.fetch.loading')}</span>
            )}
            {answer && !answer.listed && <span className={styles.fetchWarn} role="status">{t('rowEditor.fetch.notListed')}</span>}
            {answer?.listed && answer.thinking === null && <span className={styles.fetchNote} role="status">{t('rowEditor.fetch.silent')}</span>}
            {answer?.listed && answer.thinking !== null && (
                <span className={styles.fetchNote} role="status">{t('rowEditor.fetch.said', { value: t(`rowEditor.thinking.${answer.thinking}`) })}</span>
            )}
            {state.phase === 'failed' && (
                <span className={styles.fetchWarn} role="alert">
                    <TriangleAlert size={14} aria-hidden="true" /> {t(discoverErrorKey(state.error))}
                    {state.error.detail && <code className={styles.detail}>{state.error.detail}</code>}
                </span>
            )}
        </div>
    );
};

/** `auto` is the field left out: the router asks the server. */
type Thinking = ThinkingSupport | 'auto';
type Level = ThinkingLevel;

/**
 * Which model the row serves and how it is called: the model id, its name in
 * the chat, images, context length, temperature. A field left out is the
 * server's to answer, and shows what the server said (`server`); a field the
 * admin writes wins over it. Whether the model calls tools is the server's
 * alone: shown, not written.
 */
export const ModelFields: React.FC<RowEditorProps> = ({ row, kind, disabled, idPrefix, onPatch, server }) => {
    const { t } = useTranslation();
    const id = (field: string) => `${idPrefix}-${field}`;
    const saidImages = server?.images ?? null;
    const saidWindow = server?.context_length ?? null;
    const saidTools = server?.tools ?? null;
    const yesNo = (value: boolean) => t(value ? 'rowEditor.images.on' : 'rowEditor.images.off');
    // What is typed in the window while it has focus: emptied, it stays empty to type in (the row's value is
    // dropped at once), and the server's value comes back only when the field is left.
    const [typedWindow, setTypedWindow] = useState<string | null>(null);

    return (
        <>
            {hasField(kind, 'model') && (
                <RowField label={t('rowEditor.fields.model')} htmlFor={id('model')} hint={t(kind?.can_pull ? 'rowEditor.model.hintPull' : 'rowEditor.model.hint')}>
                    <input id={id('model')} type="text" className="ui-input" disabled={disabled}
                        value={row.model || ''} placeholder={kind?.model_example}
                        onChange={(e) => onPatch(e.target.value ? { model: e.target.value } : {}, e.target.value ? [] : ['model'])} />
                </RowField>
            )}
            {hasField(kind, 'label') && (
                <RowField label={t('rowEditor.fields.label')} htmlFor={id('label')}>
                    <input id={id('label')} type="text" className="ui-input" disabled={disabled}
                        value={row.label || ''}
                        placeholder={row.model ? `${row.model} @ ${row.group || 'gpu1'}` : ''}
                        onChange={(e) => onPatch(e.target.value ? { label: e.target.value } : {}, e.target.value ? [] : ['label'])} />
                </RowField>
            )}
            {hasField(kind, 'images') && (
                <RowField label={t('rowEditor.fields.images')} htmlFor={id('images')}
                    hint={<>
                        {t('rowEditor.images.hint')}{' '}
                        <Source written={row.images !== undefined} said={saidImages === null ? null : yesNo(saidImages)} disabled={disabled} onReset={() => onPatch({}, ['images'])} />
                    </>}>
                    <SelectMenu id={id('images')} value={triState(row.images)}
                        options={triOptions(t, 'images', saidImages === null ? t('rowEditor.images.auto') : t('rowEditor.source.serverValue', { value: yesNo(saidImages) }))} disabled={disabled}
                        onChange={(value) => onPatch(value === 'auto' ? {} : { images: value === 'on' }, value === 'auto' ? ['images'] : [])} />
                </RowField>
            )}
            {hasField(kind, 'context_length') && (
                <RowField label={t('rowEditor.fields.contextLength')} htmlFor={id('ctx')}
                    hint={<Source written={row.context_length !== undefined} said={saidWindow === null ? null : saidWindow.toLocaleString()} disabled={disabled} onReset={() => onPatch({}, ['context_length'])} />}>
                    {/* The server's window is the field's value while the row leaves it empty: editing it writes the row's. */}
                    <input id={id('ctx')} type="text" inputMode="numeric" className="ui-input" disabled={disabled}
                        value={typedWindow ?? row.context_length ?? saidWindow ?? ''}
                        placeholder={saidWindow === null ? t('rowEditor.contextLength.unknown') : saidWindow.toLocaleString()}
                        onFocus={(e) => setTypedWindow(e.target.value)}
                        onBlur={() => setTypedWindow(null)}
                        onChange={(e) => {
                            setTypedWindow(e.target.value);
                            const tokens = Number.parseInt(e.target.value.replace(/[^0-9]/g, ''), 10);
                            const ok = Number.isFinite(tokens) && tokens > 0;
                            onPatch(ok ? { context_length: tokens } : {}, ok ? [] : ['context_length']);
                        }} />
                </RowField>
            )}
            {hasField(kind, 'model') && saidTools !== null && (
                <RowField label={t('rowEditor.fields.tools')} hint={<span className={styles.source}><span className={styles.fromServer}>{t('rowEditor.source.server')}</span></span>}>
                    <p className={styles.readOnly}>{yesNo(saidTools)}</p>
                </RowField>
            )}
            {hasField(kind, 'temperature') && (
                <RowField label={t('rowEditor.fields.temperature')} htmlFor={id('temp')}>
                    <input id={id('temp')} type="text" inputMode="decimal" className="ui-input" disabled={disabled}
                        value={row.temperature ?? '0.2'} placeholder="0.2"
                        onChange={(e) => onPatch({ temperature: e.target.value })} />
                </RowField>
            )}
        </>
    );
};

/**
 * Whether the model thinks, how that is sent, and how deep (T, L). The depths
 * and the way of sending go away on a row that does not think. With `fetch`,
 * the server can be asked of the model now.
 */
export const ThinkingFields: React.FC<RowEditorProps & { fetch?: FactsFetch }> = ({ row, kind, disabled, idPrefix, onPatch, server, fetch }) => {
    const { t } = useTranslation();
    const thinking: Thinking = row.thinking ?? 'auto';
    const said = server?.thinking ?? null;
    const effectiveThinking = thinking === 'auto' ? said : thinking;
    const thinkingOptions: SelectMenuOption<Thinking>[] = [
        { value: 'auto', label: said === null ? t('rowEditor.thinking.auto') : t('rowEditor.source.serverValue', { value: t(`rowEditor.thinking.${said}`) }) },
        { value: 'toggle', label: t('rowEditor.thinking.toggle'), meta: t('rowEditor.thinking.toggleMeta') },
        { value: 'always', label: t('rowEditor.thinking.always'), meta: t('rowEditor.thinking.alwaysMeta') },
        { value: 'none', label: t('rowEditor.thinking.none'), meta: t('rowEditor.thinking.noneMeta') },
    ];
    // The depths the family's API takes, shallow to deep, as the API spells
    // them (thinking-levels-all-2026-10-24.md); none on a way of saying it
    // that has no depth.
    const familyLevels: readonly Level[] = row.thinking_wire === 'chat_template_kwargs' ? [] : kind?.thinking_levels ?? [];
    const levelOptions: SelectMenuOption<Level | 'default'>[] = [
        { value: 'default', label: t('rowEditor.thinkingLevel.default') },
        ...familyLevels.map((level) => ({ value: level, label: level })),
    ];
    // `auto` is the field left out: the router picks the way from what the server answers. The others are listed
    // with what each sends, so a way is chosen by what it does and not by its name.
    const wireOptions: SelectMenuOption<ThinkingWire | 'auto'>[] = [
        { value: 'auto', label: t('rowEditor.thinkingWire.auto'), meta: t('rowEditor.thinkingWire.autoMeta') },
        ...(kind?.thinking_wires ?? []).map((wire) => ({ value: wire, label: wire, meta: t(`rowEditor.thinkingWire.${wire}`) })),
    ];
    const id = (field: string) => `${idPrefix}-${field}`;
    const offered: readonly Level[] = row.thinking_levels ?? [];
    const thinks = effectiveThinking !== 'none';

    return (
        <>
            {hasField(kind, 'thinking') && (
                <RowField label={t('rowEditor.fields.thinking')} htmlFor={id('thinking')}
                    hint={<>
                        {t(`rowEditor.thinking.hint.${effectiveThinking ?? 'unknown'}`)}{' '}
                        <Source written={row.thinking !== undefined} said={said === null ? null : t(`rowEditor.thinking.${said}`)} disabled={disabled} onReset={() => onPatch({}, ['thinking'])} />
                    </>}>
                    <SelectMenu<Thinking> id={id('thinking')} value={thinking} options={thinkingOptions} disabled={disabled}
                        onChange={(value) => onPatch(value === 'auto' ? {} : { thinking: value }, value === 'auto' ? ['thinking'] : [])} />
                    {fetch && <FetchLine fetch={fetch} disabled={disabled} />}
                </RowField>
            )}
            {hasField(kind, 'thinking_wire') && wireOptions.length > 1 && thinks && (
                <RowField label={t('rowEditor.fields.thinkingWire')} htmlFor={id('wire')}
                    hint={row.thinking_wire ? t(`rowEditor.thinkingWire.${row.thinking_wire}`) : t(`rowEditor.thinkingWire.hint.${kind?.service}`)}>
                    <SelectMenu<ThinkingWire | 'auto'> id={id('wire')} value={row.thinking_wire ?? 'auto'} options={wireOptions} disabled={disabled}
                        onChange={(value) => onPatch(value === 'auto' ? {} : { thinking_wire: value }, value === 'auto' ? ['thinking_wire'] : [])} />
                </RowField>
            )}
            {hasField(kind, 'thinking_level') && thinks && familyLevels.length > 0 && (
                <RowField label={t('rowEditor.fields.thinkingLevel')} htmlFor={id('level')} hint={t('rowEditor.thinkingLevel.hint')}>
                    <SelectMenu<Level | 'default'> id={id('level')} value={row.thinking_level ?? 'default'} options={levelOptions} disabled={disabled}
                        onChange={(value) => onPatch(value === 'default' ? {} : { thinking_level: value }, value === 'default' ? ['thinking_level'] : [])} />
                </RowField>
            )}
            {hasField(kind, 'thinking_levels') && thinks && familyLevels.length > 0 && (
                <RowField label={t('rowEditor.fields.thinkingLevels')} hint={t('rowEditor.thinkingLevels.hint')}>
                    <div className={styles.choices} role="group" aria-label={t('rowEditor.fields.thinkingLevels')}>
                        {familyLevels.map((level) => (
                            <label key={level} className={styles.choice}>
                                <input type="checkbox" checked={offered.includes(level)} disabled={disabled}
                                    onChange={() => {
                                        const next = familyLevels.filter((other) => (other === level ? !offered.includes(level) : offered.includes(other)));
                                        onPatch(next.length ? { thinking_levels: next } : {}, next.length ? [] : ['thinking_levels']);
                                    }} />
                                <span>{level}</span>
                            </label>
                        ))}
                    </div>
                </RowField>
            )}
        </>
    );
};
