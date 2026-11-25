import React, { useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { TFunction } from 'i18next';
import SelectMenu from '../../../components/SelectMenu';
import type { SelectMenuOption } from '../../../components/SelectMenu';
import RowField from '../../../components/RowField';
import { hasField } from './kinds';
import type { ThinkingLevel, ThinkingSupport, ThinkingWire } from '@sskrc/ai-router-types/aiSettings';
import { triOptions, triState } from './rowEditor';
import type { RowEditorProps } from './rowEditor';
import { autoTargets, holdsTarget } from './autoSettings';
import type { AutoField, AutoTargets } from './autoSettings';
import styles from './LlmFields.module.css';

/**
 * Where a field's value comes from: the model's auto fetch (model-checks-2026-11-25.md), the value it found written
 * to the field or the field left empty, which reads it; else the server (model-facts-from-backend-2026-11-22.md);
 * else the admin's hand, with the way back to the fetched or the server's value. Nothing where none says.
 */
const Source: React.FC<{ written: boolean; holds: boolean; fetched: string | null; server: string | null; disabled: boolean; onReset: () => void }> = ({ written, holds, fetched, server, disabled, onReset }) => {
    const { t } = useTranslation();
    if (fetched !== null && holds) return <span className={styles.source}><span className={styles.fromServer}>{t('rowEditor.source.fetched')}</span></span>;
    if (!written) return server === null ? null : <span className={styles.source}><span className={styles.fromServer}>{t('rowEditor.source.server')}</span></span>;
    const said = fetched ?? server;
    return (
        <span className={styles.source}>
            <span className={styles.byAdmin}>{t('rowEditor.source.admin')}</span>
            {said !== null && (
                <>
                    <span>{fetched !== null ? t('rowEditor.source.fetchedSays', { value: said }) : t('rowEditor.source.serverSays', { value: said })}</span>
                    <button type="button" className={styles.reset} disabled={disabled} onClick={onReset}>{fetched !== null ? t('rowEditor.source.resetFetched') : t('rowEditor.source.reset')}</button>
                </>
            )}
        </span>
    );
};

/** The label of the option that leaves the field to others: the fetched value, the server's, or the field's own `auto`. */
const autoLabel = (t: TFunction, fetched: string | null, server: string | null, plain: string): string =>
    fetched !== null ? t('rowEditor.source.fetchedValue', { value: fetched }) : server !== null ? t('rowEditor.source.serverValue', { value: server }) : plain;

/** Whether the field holds what the fetch found, for its badge (`holdsTarget`). */
const holds = (row: RowEditorProps['row'], field: AutoField, targets: AutoTargets): boolean => field in targets && holdsTarget(row, field, targets);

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
export const ModelFields: React.FC<RowEditorProps> = ({ row, kind, disabled, idPrefix, onPatch, server, checked }) => {
    const { t } = useTranslation();
    const id = (field: string) => `${idPrefix}-${field}`;
    // What the auto fetch found comes before what the server says (model-checks-2026-11-25.md).
    const targets = autoTargets(row, kind, checked);
    const fetchedImages = targets.images ?? null;
    const fetchedWindow = targets.context_length ?? null;
    const saidWindow = fetchedWindow ?? server?.context_length ?? null;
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
                        <Source written={row.images !== undefined} holds={holds(row, 'images', targets)} fetched={fetchedImages === null ? null : yesNo(fetchedImages)}
                            server={server?.images === undefined || server.images === null ? null : yesNo(server.images)} disabled={disabled} onReset={() => onPatch({}, ['images'])} />
                    </>}>
                    <SelectMenu id={id('images')} value={triState(row.images)}
                        options={triOptions(t, 'images', autoLabel(t, fetchedImages === null ? null : yesNo(fetchedImages), server?.images === undefined || server.images === null ? null : yesNo(server.images), t('rowEditor.images.auto')))} disabled={disabled}
                        onChange={(value) => onPatch(value === 'auto' ? {} : { images: value === 'on' }, value === 'auto' ? ['images'] : [])} />
                </RowField>
            )}
            {hasField(kind, 'context_length') && (
                <RowField label={t('rowEditor.fields.contextLength')} htmlFor={id('ctx')}
                    hint={<Source written={row.context_length !== undefined} holds={holds(row, 'context_length', targets)} fetched={fetchedWindow === null ? null : fetchedWindow.toLocaleString()}
                        server={server?.context_length === undefined || server.context_length === null ? null : server.context_length.toLocaleString()} disabled={disabled} onReset={() => onPatch({}, ['context_length'])} />}>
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
 * and the way of sending go away on a row that does not think. A field left
 * empty reads what the model's auto fetch found, else what the server says.
 */
export const ThinkingFields: React.FC<RowEditorProps> = ({ row, kind, disabled, idPrefix, onPatch, server, checked }) => {
    const { t } = useTranslation();
    const thinking: Thinking = row.thinking ?? 'auto';
    const targets = autoTargets(row, kind, checked);
    const fetched = targets.thinking ?? null;
    const said = fetched ?? server?.thinking ?? null;
    const effectiveThinking = thinking === 'auto' ? said : thinking;
    const effectiveWire = row.thinking_wire ?? targets.thinking_wire ?? null;
    const label = (support: ThinkingSupport | null) => (support === null ? null : t(`rowEditor.thinking.${support}`));
    const thinkingOptions: SelectMenuOption<Thinking>[] = [
        { value: 'auto', label: autoLabel(t, label(fetched), label(server?.thinking ?? null), t('rowEditor.thinking.auto')) },
        { value: 'toggle', label: t('rowEditor.thinking.toggle'), meta: t('rowEditor.thinking.toggleMeta') },
        { value: 'always', label: t('rowEditor.thinking.always'), meta: t('rowEditor.thinking.alwaysMeta') },
        { value: 'none', label: t('rowEditor.thinking.none'), meta: t('rowEditor.thinking.noneMeta') },
    ];
    // The depths the family's API takes, shallow to deep, as the API spells
    // them (thinking-levels-all-2026-10-24.md); none on a way of saying it
    // that has no depth.
    const familyLevels: readonly Level[] = effectiveWire === 'chat_template_kwargs' ? [] : kind?.thinking_levels ?? [];
    const levelOptions: SelectMenuOption<Level | 'default'>[] = [
        { value: 'default', label: t('rowEditor.thinkingLevel.default') },
        ...familyLevels.map((level) => ({ value: level, label: level })),
    ];
    // `auto` is the field left out: the router picks the way from what the server answers. The others are listed
    // with what each sends, so a way is chosen by what it does and not by its name.
    const wireOptions: SelectMenuOption<ThinkingWire | 'auto'>[] = [
        { value: 'auto', label: targets.thinking_wire ? t('rowEditor.source.fetchedValue', { value: targets.thinking_wire }) : t('rowEditor.thinkingWire.auto'), meta: t('rowEditor.thinkingWire.autoMeta') },
        ...(kind?.thinking_wires ?? []).map((wire) => ({ value: wire, label: wire, meta: t(`rowEditor.thinkingWire.${wire}`) })),
    ];
    const id = (field: string) => `${idPrefix}-${field}`;
    // The depths a caller may choose: the row's, else those the fetch found, else those the server lists
    // (sskrc/ai-router#20). A depth the server reads as another is named with it.
    const fetchedLevels = 'thinking_levels' in targets ? targets.thinking_levels ?? [] : null;
    const serverLevels = server?.thinking_levels?.length ? server.thinking_levels : null;
    const offered: readonly Level[] = row.thinking_levels ?? (fetchedLevels?.length ? fetchedLevels : null) ?? serverLevels ?? fetchedLevels ?? [];
    const readAs = (level: Level): Level | undefined =>
        checked?.effort?.tries.find((one) => one.level === level)?.read_as ?? server?.thinking_aliases?.[level];
    const thinks = effectiveThinking !== 'none';

    return (
        <>
            {hasField(kind, 'thinking') && (
                <RowField label={t('rowEditor.fields.thinking')} htmlFor={id('thinking')}
                    hint={<>
                        {t(`rowEditor.thinking.hint.${effectiveThinking ?? 'unknown'}`)}{' '}
                        <Source written={row.thinking !== undefined} holds={holds(row, 'thinking', targets)} fetched={label(fetched)} server={label(server?.thinking ?? null)}
                            disabled={disabled} onReset={() => onPatch({}, ['thinking'])} />
                    </>}>
                    <SelectMenu<Thinking> id={id('thinking')} value={thinking} options={thinkingOptions} disabled={disabled}
                        onChange={(value) => onPatch(value === 'auto' ? {} : { thinking: value }, value === 'auto' ? ['thinking'] : [])} />
                </RowField>
            )}
            {hasField(kind, 'thinking_wire') && wireOptions.length > 1 && thinks && (
                <RowField label={t('rowEditor.fields.thinkingWire')} htmlFor={id('wire')}
                    hint={<>
                        {row.thinking_wire ? t(`rowEditor.thinkingWire.${row.thinking_wire}`) : t(`rowEditor.thinkingWire.hint.${kind?.service}`)}{' '}
                        <Source written={row.thinking_wire !== undefined} holds={holds(row, 'thinking_wire', targets)} fetched={targets.thinking_wire ?? null} server={null}
                            disabled={disabled} onReset={() => onPatch({}, ['thinking_wire'])} />
                    </>}>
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
                <RowField label={t('rowEditor.fields.thinkingLevels')}
                    hint={<>
                        {t('rowEditor.thinkingLevels.hint')}{' '}
                        <Source written={row.thinking_levels !== undefined} holds={holds(row, 'thinking_levels', targets)}
                            fetched={fetchedLevels === null ? null : fetchedLevels.length ? fetchedLevels.join(', ') : t('rowEditor.auto.effort.noneLevels')}
                            server={serverLevels === null ? null : serverLevels.join(', ')} disabled={disabled} onReset={() => onPatch({}, ['thinking_levels'])} />
                    </>}>
                    <div className={styles.choices} role="group" aria-label={t('rowEditor.fields.thinkingLevels')}>
                        {familyLevels.map((level) => (
                            <label key={level} className={styles.choice}>
                                <input type="checkbox" checked={offered.includes(level)} disabled={disabled}
                                    onChange={() => {
                                        const next = familyLevels.filter((other) => (other === level ? !offered.includes(level) : offered.includes(other)));
                                        onPatch(next.length ? { thinking_levels: next } : {}, next.length ? [] : ['thinking_levels']);
                                    }} />
                                <span>{level}</span>
                                {readAs(level) && <span className={styles.alias}>{t('rowEditor.thinkingLevels.readAs', { level: readAs(level) })}</span>}
                            </label>
                        ))}
                    </div>
                </RowField>
            )}
        </>
    );
};
