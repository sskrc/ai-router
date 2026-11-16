import React from 'react';
import { useTranslation } from 'react-i18next';
import SelectMenu from '../../../components/SelectMenu';
import RowField from '../../../components/RowField';
import { hasField } from './kinds';
import type { RowEditorProps } from './rowEditor';

/** How many requests go to the model at once: a model row's. */
export const ParallelField: React.FC<RowEditorProps> = ({ row, kind, disabled, idPrefix, onPatch }) => {
    const { t } = useTranslation();
    if (!hasField(kind, 'max_parallel')) return null;
    return (
        <RowField label={t('rowEditor.fields.maxParallel')} htmlFor={`${idPrefix}-parallel`} hint={t('rowEditor.maxParallel.hint')}>
            <input id={`${idPrefix}-parallel`} type="number" min={1} max={16} step={1} className="ui-input" disabled={disabled}
                value={row.max_parallel ?? 1}
                onChange={(e) => {
                    const n = Number.parseInt(e.target.value, 10);
                    onPatch(Number.isFinite(n) && n > 1 ? { max_parallel: Math.min(n, 16) } : {}, Number.isFinite(n) && n > 1 ? [] : ['max_parallel']);
                }} />
        </RowField>
    );
};

/**
 * A llama-server in router mode says so here, so the router may ask it to let a model go (new-backends-2026-11-15.md).
 * It is the server's: on the server card it is written to every model of the server.
 */
export const RouterModeField: React.FC<RowEditorProps> = ({ row, kind, disabled, idPrefix, onPatch }) => {
    const { t } = useTranslation();
    if (!hasField(kind, 'router_mode')) return null;
    return (
        <RowField label={t('rowEditor.fields.routerMode')} htmlFor={`${idPrefix}-router-mode`} hint={t('rowEditor.routerMode.hint')}>
            <SelectMenu id={`${idPrefix}-router-mode`} value={row.router_mode ? 'on' : 'off'}
                options={[
                    { value: 'off', label: t('rowEditor.routerMode.off') },
                    { value: 'on', label: t('rowEditor.routerMode.on') },
                ]}
                disabled={disabled}
                onChange={(value) => onPatch(value === 'on' ? { router_mode: true } : {}, value === 'on' ? [] : ['router_mode'])} />
        </RowField>
    );
};

/** How the row is used once it answers: the parallel count of a model row, and the server's router mode. */
const OperationFields: React.FC<RowEditorProps> = (props) => (
    <>
        <ParallelField {...props} />
        <RouterModeField {...props} />
    </>
);

export default OperationFields;
