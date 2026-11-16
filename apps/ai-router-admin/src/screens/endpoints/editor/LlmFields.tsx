import React from 'react';
import { useTranslation } from 'react-i18next';
import SelectMenu from '../../../components/SelectMenu';
import type { SelectMenuOption } from '../../../components/SelectMenu';
import RowField from '../../../components/RowField';
import { hasField } from './kinds';
import type { ThinkingLevel, ThinkingSupport, ThinkingWire } from '@sskrc/ai-router-types/aiSettings';
import { triOptions, triState } from './rowEditor';
import type { RowEditorProps } from './rowEditor';
import styles from './LlmFields.module.css';

/** `auto` is the field left out: the router asks the server. */
type Thinking = ThinkingSupport | 'auto';
type Level = ThinkingLevel;

/**
 * Which model the row serves and how it is called: the model id, its name in
 * the chat, images, context length, temperature. A field left out is the
 * server's to answer.
 */
export const ModelFields: React.FC<RowEditorProps> = ({ row, kind, disabled, idPrefix, onPatch }) => {
    const { t } = useTranslation();
    const id = (field: string) => `${idPrefix}-${field}`;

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
                <RowField label={t('rowEditor.fields.images')} htmlFor={id('images')} hint={t('rowEditor.images.hint')}>
                    <SelectMenu id={id('images')} value={triState(row.images)} options={triOptions(t, 'images', t('rowEditor.images.auto'))} disabled={disabled}
                        onChange={(value) => onPatch(value === 'auto' ? {} : { images: value === 'on' }, value === 'auto' ? ['images'] : [])} />
                </RowField>
            )}
            {hasField(kind, 'context_length') && (
                <RowField label={t('rowEditor.fields.contextLength')} htmlFor={id('ctx')}>
                    <input id={id('ctx')} type="text" inputMode="numeric" className="ui-input" disabled={disabled}
                        value={row.context_length ?? ''}
                        placeholder={t('rowEditor.contextLength.unknown')}
                        onChange={(e) => {
                            const tokens = Number.parseInt(e.target.value.replace(/[^0-9]/g, ''), 10);
                            const ok = Number.isFinite(tokens) && tokens > 0;
                            onPatch(ok ? { context_length: tokens } : {}, ok ? [] : ['context_length']);
                        }} />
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
 * and the way of sending go away on a row that does not think.
 */
export const ThinkingFields: React.FC<RowEditorProps> = ({ row, kind, disabled, idPrefix, onPatch }) => {
    const { t } = useTranslation();
    const thinking: Thinking = row.thinking ?? 'auto';
    const effectiveThinking = thinking === 'auto' ? null : thinking;
    const thinkingOptions: SelectMenuOption<Thinking>[] = [
        { value: 'auto', label: t('rowEditor.thinking.auto') },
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
                <RowField label={t('rowEditor.fields.thinking')} htmlFor={id('thinking')} hint={t(`rowEditor.thinking.hint.${effectiveThinking ?? 'unknown'}`)}>
                    <SelectMenu<Thinking> id={id('thinking')} value={thinking} options={thinkingOptions} disabled={disabled}
                        onChange={(value) => onPatch(value === 'auto' ? {} : { thinking: value }, value === 'auto' ? ['thinking'] : [])} />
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
