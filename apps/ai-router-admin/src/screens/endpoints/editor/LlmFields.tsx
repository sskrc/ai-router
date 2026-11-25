import React, { useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { TFunction } from 'i18next';
import { FlaskConical, LoaderCircle, TriangleAlert } from 'lucide-react';
import SelectMenu from '../../../components/SelectMenu';
import type { SelectMenuOption } from '../../../components/SelectMenu';
import RowField from '../../../components/RowField';
import { hasField } from './kinds';
import type { ThinkingLevel, ThinkingSupport, ThinkingWire } from '@sskrc/ai-router-types/aiSettings';
import { triOptions, triState } from './rowEditor';
import type { RowEditorProps } from './rowEditor';
import { checkErrorKey } from './serverModel';
import { askKey } from './useDiscover';
import type { AskState } from './useDiscover';
import type { Checked, ModelCheckAnswer, ModelCheckPart } from '../../../api/types';
import styles from './LlmFields.module.css';

/** Where a value the row leaves to others comes from: a trial of the model (model-checks-2026-11-25.md), or its server. */
type From = 'checked' | 'server';

/**
 * Where a field's value comes from (model-facts-from-backend-2026-11-22.md): what was found when the model was
 * tried, or the server, where the row leaves the field empty; the admin, where the row has it, which wins over
 * both, with the way back to theirs. Nothing where none says.
 */
const Source: React.FC<{ written: boolean; said: string | null; from: From; disabled: boolean; onReset: () => void }> = ({ written, said, from, disabled, onReset }) => {
    const { t } = useTranslation();
    if (!written && said === null) return null;
    const label = from === 'checked' ? t('rowEditor.source.checked') : t('rowEditor.source.server');
    if (!written) return <span className={styles.source}><span className={styles.fromServer}>{label}</span></span>;
    return (
        <span className={styles.source}>
            <span className={styles.byAdmin}>{t('rowEditor.source.admin')}</span>
            {said !== null && (
                <>
                    <span>{from === 'checked' ? t('rowEditor.source.checkedSays', { value: said }) : t('rowEditor.source.serverSays', { value: said })}</span>
                    <button type="button" className={styles.reset} disabled={disabled} onClick={onReset}>{from === 'checked' ? t('rowEditor.source.resetChecked') : t('rowEditor.source.reset')}</button>
                </>
            )}
        </span>
    );
};

/** The label of the option that leaves the field to others: what they say, or the field's own `auto`. */
const autoLabel = (t: TFunction, said: string | null, from: From, plain: string): string =>
    said === null ? plain : from === 'checked' ? t('rowEditor.source.checkedValue', { value: said }) : t('rowEditor.source.serverValue', { value: said });

/**
 * Trying the model by calling it (`POST /admin/models/check`, model-checks-2026-11-25.md): the router loads it,
 * calls it, and keeps what it found, which is read from then on where the row leaves the field empty.
 */
export interface CheckPress {
    /** The row is saved as drawn: the router tries the saved row. */
    ready: boolean;
    /** The latest trial; `for` is the part it tried (`askKey(part)`). */
    state: AskState<ModelCheckAnswer>;
    run: (part: ModelCheckPart) => void;
}

/** A part's press, when it was last tried, and what is happening or went wrong; `children` is what was found. */
const CheckLine: React.FC<{ part: ModelCheckPart; check: CheckPress; disabled: boolean; checkedAt: number | undefined; children?: React.ReactNode }> = ({ part, check, disabled, checkedAt, children }) => {
    const { t } = useTranslation();
    const mine = check.state.phase !== 'idle' && check.state.for === askKey(part);
    const busy = check.state.phase === 'loading';
    return (
        <div className={styles.check}>
            {children}
            <div className={styles.checkBar}>
                <button type="button" className="ui-outline-action" disabled={disabled || !check.ready || busy} onClick={() => check.run(part)}>
                    <FlaskConical size={14} aria-hidden="true" /> {t(checkedAt === undefined ? 'rowEditor.check.button' : 'rowEditor.check.again')}
                </button>
                <span className="ui-field-hint">
                    {checkedAt === undefined ? t('rowEditor.check.never') : t('rowEditor.check.at', { when: new Date(checkedAt).toLocaleString() })}{' '}
                    {check.ready ? t('rowEditor.check.cost') : t('rowEditor.check.saveFirst')}
                </span>
            </div>
            {mine && check.state.phase === 'loading' && (
                <span className={styles.checkNote} role="status"><LoaderCircle size={14} className={styles.spin} aria-hidden="true" /> {t('rowEditor.check.loading')}</span>
            )}
            {mine && check.state.phase === 'failed' && (
                <span className={styles.checkWarn} role="alert">
                    <TriangleAlert size={14} aria-hidden="true" /> {t(checkErrorKey(check.state.error))}
                    {check.state.error.detail && <code className={styles.detail}>{check.state.error.detail}</code>}
                </span>
            )}
        </div>
    );
};

/** What trying the model's thinking found: how it thinks and the way that does it, and each way on and off. */
const ThinkingFound: React.FC<{ found: NonNullable<Checked['thinking']> }> = ({ found }) => {
    const { t } = useTranslation();
    const support = t(`rowEditor.thinking.${found.support}`);
    return (
        <>
            <span className={styles.checkNote}>{found.wire ? t('rowEditor.check.thinking.resultWire', { support, wire: found.wire }) : t('rowEditor.check.thinking.result', { support })}</span>
            {found.in_content && <span className={styles.checkWarn} role="status"><TriangleAlert size={14} aria-hidden="true" /> {t('rowEditor.check.thinking.inContent')}</span>}
            <div className={styles.triesBox}>
            <table className={styles.tries}>
                <thead>
                    <tr><th scope="col">{t('rowEditor.check.thinking.wire')}</th><th scope="col">{t('rowEditor.check.thinking.on')}</th><th scope="col">{t('rowEditor.check.thinking.off')}</th></tr>
                </thead>
                <tbody>
                    {found.tries.map((one) => (
                        <tr key={one.wire ?? 'one'} className={one.wire === found.wire ? styles.chosen : undefined} title={one.detail}>
                            <td className={styles.mono}>{one.wire ?? t('rowEditor.check.thinking.oneWay')}</td>
                            <td>{t(`rowEditor.check.thinking.reply.${one.on}`)}</td>
                            <td>{t(`rowEditor.check.thinking.reply.${one.off}`)}</td>
                        </tr>
                    ))}
                </tbody>
            </table>
            </div>
        </>
    );
};

/** What trying the depths found: the depths that change the thinking, and each depth with how much it thought. */
const EffortFound: React.FC<{ found: NonNullable<Checked['effort']> }> = ({ found }) => {
    const { t } = useTranslation();
    return (
        <>
            <span className={styles.checkNote}>{found.levels.length ? t('rowEditor.check.effort.result', { levels: found.levels.join(', ') }) : t('rowEditor.check.effort.unchanged')}</span>
            <div className={styles.triesBox}>
                <table className={styles.tries}>
                    <thead>
                        <tr><th scope="col">{t('rowEditor.check.effort.level')}</th><th scope="col">{t('rowEditor.check.effort.taken')}</th><th scope="col">{t('rowEditor.check.effort.amount')}</th></tr>
                    </thead>
                    <tbody>
                        {found.tries.map((one) => (
                            <tr key={one.level} className={found.levels.includes(one.level) ? styles.chosen : undefined} title={one.detail}>
                                <td className={styles.mono}>{one.level}</td>
                                <td>{t(one.taken ? 'rowEditor.check.effort.yes' : 'rowEditor.check.effort.no')}</td>
                                <td>{one.taken ? one.thinking.toLocaleString() : '-'}</td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            </div>
        </>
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
export const ModelFields: React.FC<RowEditorProps & { check?: CheckPress }> = ({ row, kind, disabled, idPrefix, onPatch, server, checked, check }) => {
    const { t } = useTranslation();
    const id = (field: string) => `${idPrefix}-${field}`;
    // What a trial found comes before what the server says (model-checks-2026-11-25.md). An Ollama's window is the
    // router's own `num_ctx`, which its calls ask for whatever was found.
    const triedImages = checked?.images?.supported ?? null;
    const imagesFrom: From = triedImages !== null ? 'checked' : 'server';
    const saidImages = triedImages ?? server?.images ?? null;
    const triedWindow = row.service === 'ollama' ? null : checked?.context?.tokens ?? null;
    const windowFrom: From = triedWindow !== null ? 'checked' : 'server';
    const saidWindow = triedWindow ?? server?.context_length ?? null;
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
                        <Source written={row.images !== undefined} said={saidImages === null ? null : yesNo(saidImages)} from={imagesFrom} disabled={disabled} onReset={() => onPatch({}, ['images'])} />
                    </>}>
                    <SelectMenu id={id('images')} value={triState(row.images)}
                        options={triOptions(t, 'images', autoLabel(t, saidImages === null ? null : yesNo(saidImages), imagesFrom, t('rowEditor.images.auto')))} disabled={disabled}
                        onChange={(value) => onPatch(value === 'auto' ? {} : { images: value === 'on' }, value === 'auto' ? ['images'] : [])} />
                    {check && (
                        <CheckLine part="images" check={check} disabled={disabled} checkedAt={checked?.images?.checked_at}>
                            {checked?.images && (
                                <span className={styles.checkNote}>{t(checked.images.supported ? 'rowEditor.check.images.read' : 'rowEditor.check.images.unread', { answer: checked.images.answer })}</span>
                            )}
                        </CheckLine>
                    )}
                </RowField>
            )}
            {hasField(kind, 'context_length') && (
                <RowField label={t('rowEditor.fields.contextLength')} htmlFor={id('ctx')}
                    hint={<Source written={row.context_length !== undefined} said={saidWindow === null ? null : saidWindow.toLocaleString()} from={windowFrom} disabled={disabled} onReset={() => onPatch({}, ['context_length'])} />}>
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
                    {check && (
                        <CheckLine part="context" check={check} disabled={disabled} checkedAt={checked?.context?.checked_at}>
                            {checked?.context && <span className={styles.checkNote}>{t('rowEditor.check.context.result', { tokens: checked.context.tokens.toLocaleString() })}</span>}
                        </CheckLine>
                    )}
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
 * and the way of sending go away on a row that does not think. With `check`,
 * the model can be tried: each way of telling it, on and off.
 */
export const ThinkingFields: React.FC<RowEditorProps & { check?: CheckPress }> = ({ row, kind, disabled, idPrefix, onPatch, server, checked, check }) => {
    const { t } = useTranslation();
    const thinking: Thinking = row.thinking ?? 'auto';
    const tried = checked?.thinking ?? null;
    const from: From = tried ? 'checked' : 'server';
    const said = tried?.support ?? server?.thinking ?? null;
    const effectiveThinking = thinking === 'auto' ? said : thinking;
    const effectiveWire = row.thinking_wire ?? tried?.wire ?? null;
    const thinkingOptions: SelectMenuOption<Thinking>[] = [
        { value: 'auto', label: autoLabel(t, said === null ? null : t(`rowEditor.thinking.${said}`), from, t('rowEditor.thinking.auto')) },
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
        { value: 'auto', label: tried?.wire ? t('rowEditor.source.checkedValue', { value: tried.wire }) : t('rowEditor.thinkingWire.auto'), meta: t('rowEditor.thinkingWire.autoMeta') },
        ...(kind?.thinking_wires ?? []).map((wire) => ({ value: wire, label: wire, meta: t(`rowEditor.thinkingWire.${wire}`) })),
    ];
    const id = (field: string) => `${idPrefix}-${field}`;
    // The depths a caller may choose: the row's, else those a trial found to change how much the model thinks.
    const triedLevels = checked?.effort?.levels ?? null;
    const offered: readonly Level[] = row.thinking_levels ?? triedLevels ?? [];
    const thinks = effectiveThinking !== 'none';

    return (
        <>
            {hasField(kind, 'thinking') && (
                <RowField label={t('rowEditor.fields.thinking')} htmlFor={id('thinking')}
                    hint={<>
                        {t(`rowEditor.thinking.hint.${effectiveThinking ?? 'unknown'}`)}{' '}
                        <Source written={row.thinking !== undefined} said={said === null ? null : t(`rowEditor.thinking.${said}`)} from={from} disabled={disabled} onReset={() => onPatch({}, ['thinking'])} />
                    </>}>
                    <SelectMenu<Thinking> id={id('thinking')} value={thinking} options={thinkingOptions} disabled={disabled}
                        onChange={(value) => onPatch(value === 'auto' ? {} : { thinking: value }, value === 'auto' ? ['thinking'] : [])} />
                    {check && (
                        <CheckLine part="thinking" check={check} disabled={disabled} checkedAt={tried?.checked_at}>
                            {tried && <ThinkingFound found={tried} />}
                        </CheckLine>
                    )}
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
                <RowField label={t('rowEditor.fields.thinkingLevels')}
                    hint={<>
                        {t('rowEditor.thinkingLevels.hint')}{' '}
                        <Source written={row.thinking_levels !== undefined} said={triedLevels === null ? null : triedLevels.length ? triedLevels.join(', ') : t('rowEditor.check.effort.noneLevels')}
                            from="checked" disabled={disabled} onReset={() => onPatch({}, ['thinking_levels'])} />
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
                            </label>
                        ))}
                    </div>
                    {check && (
                        <CheckLine part="effort" check={check} disabled={disabled} checkedAt={checked?.effort?.checked_at}>
                            {checked?.effort && <EffortFound found={checked.effort} />}
                        </CheckLine>
                    )}
                </RowField>
            )}
        </>
    );
};
