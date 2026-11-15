import React from 'react';
import { useTranslation } from 'react-i18next';
import SelectMenu from '../../../components/SelectMenu';
import RowField from '../../../components/RowField';
import { hasField } from './kinds';
import { triOptions, triState } from './rowEditor';
import type { RowEditorProps } from './rowEditor';

/**
 * How the row is used once it answers: how many requests go to it at once,
 * and whether a read waits for the user (SR-25). Both are a model row's. A
 * llama-server in router mode says so here, so the router may ask it to let a
 * model go (new-backends-2026-11-15.md).
 */
const OperationFields: React.FC<RowEditorProps> = ({ row, kind, disabled, idPrefix, onPatch }) => {
    const { t } = useTranslation();
    const id = (field: string) => `${idPrefix}-${field}`;
    return (
        <>
            {hasField(kind, 'max_parallel') && (
                <RowField label={t('rowEditor.fields.maxParallel')} htmlFor={id('parallel')} hint={t('rowEditor.maxParallel.hint')}>
                    <input id={id('parallel')} type="number" min={1} max={16} step={1} className="glass-input" disabled={disabled}
                        value={row.max_parallel ?? 1}
                        onChange={(e) => {
                            const n = Number.parseInt(e.target.value, 10);
                            onPatch(Number.isFinite(n) && n > 1 ? { max_parallel: Math.min(n, 16) } : {}, Number.isFinite(n) && n > 1 ? [] : ['max_parallel']);
                        }} />
                </RowField>
            )}
            {hasField(kind, 'router_mode') && (
                <RowField label={t('rowEditor.fields.routerMode')} htmlFor={id('router-mode')} hint={t('rowEditor.routerMode.hint')}>
                    <SelectMenu id={id('router-mode')} value={row.router_mode ? 'on' : 'off'}
                        options={[
                            { value: 'off', label: t('rowEditor.routerMode.off') },
                            { value: 'on', label: t('rowEditor.routerMode.on') },
                        ]}
                        disabled={disabled}
                        onChange={(value) => onPatch(value === 'on' ? { router_mode: true } : {}, value === 'on' ? [] : ['router_mode'])} />
                </RowField>
            )}
            {hasField(kind, 'confirm_reads') && (
                <RowField label={t('rowEditor.fields.confirmReads')} htmlFor={id('confirm')} hint={t('rowEditor.confirmReads.hint')}>
                    <SelectMenu id={id('confirm')} value={triState(row.confirm_reads)} options={triOptions(t, 'confirmReads', t('rowEditor.confirmReads.auto'))} disabled={disabled}
                        onChange={(value) => onPatch(value === 'auto' ? {} : { confirm_reads: value === 'on' }, value === 'auto' ? ['confirm_reads'] : [])} />
                </RowField>
            )}
        </>
    );
};

export default OperationFields;
