import React from 'react';
import { useTranslation } from 'react-i18next';
import { ArrowDown, ArrowUp, ArrowUpDown, ChevronDown, Info, Trash2, Undo2 } from 'lucide-react';
import type { SelectMenuOption } from '@rag-system/ui-kit/components/SelectMenu';
import ConnectionFields from './ConnectionFields';
import LimitFields from './LimitFields';
import { ModelFields, ThinkingFields } from './LlmFields';
import OperationFields from './OperationFields';
import RowBlock from './RowBlock';
import RowStatusCells, { Cell } from './RowStatusCells';
import { hostOf, rowName } from './endpointRows';
import type { ServiceChangeNotice } from './endpointRows';
import { hasField, hasLimitFields } from './kinds';
import { serviceIcon } from './serviceIcons';
import type { RowSort, SortColumn } from './rowOrder';
import type { RowEditorProps } from './rowEditor';
import type { RowStatus } from '../../../api/types';
import styles from './BackendRowCard.module.css';

/**
 * The head of the rows' table: the columns each row's line fills. The name,
 * the group and the connection sort the table. The other headings are hidden
 * from screen readers (each cell reads out its own label) and on a narrow
 * screen (where each cell shows its label), where only the sort buttons stay.
 */
export const BackendRowsHead: React.FC<{
    sort: RowSort;
    onSort: (column: SortColumn) => void;
}> = ({ sort, onSort }) => {
    const { t } = useTranslation();
    const sortButton = (column: SortColumn) => {
        const label = t(`rowEditor.columns.${column}`);
        const active = sort?.column === column;
        const Icon = !active ? ArrowUpDown : sort.descending ? ArrowDown : ArrowUp;
        const order = !active ? 'none' : sort.descending ? 'desc' : 'asc';
        return (
            <button type="button" className={`ui-plain-button ${styles.sortButton} ${active ? styles.sortActive : ''}`}
                aria-pressed={active} title={t('rowEditor.sort.by', { column: label, order: t(`rowEditor.sort.${order}`) })}
                onClick={() => onSort(column)}>
                {label}
                <Icon size={12} aria-hidden="true" />
            </button>
        );
    };
    const heading = (column: string) => <span className={styles.headStatic} aria-hidden="true">{t(`rowEditor.columns.${column}`)}</span>;
    return (
        <div className={`${styles.line} ${styles.lineLive} ${styles.head}`}>
            {sortButton('name')}
            {sortButton('group')}
            {sortButton('liveness')}
            {heading('loaded')}
            <span className={styles.headStatic} />
        </div>
    );
};

/**
 * One backend row: a line of the table that answers "what is this and is it
 * working" without opening it, and the fields grouped by question underneath:
 * where it runs, which model, how it thinks, its limits, how it is used
 * (ai-backends-row-layout-2026-10-26.md).
 */
const BackendRowCard: React.FC<RowEditorProps & {
    open: boolean;
    onToggle: () => void;
    onRemove: () => void;
    notices: ServiceChangeNotice[];
    onUndo: () => void;
    serviceOptions: SelectMenuOption[];
    groups: { name: string; members: number[] }[];
    describeGroup: (name: string) => string;
    onServiceChange: (service: string) => void;
    /** What the router's last round found of the row; none for a row not saved yet. */
    status: RowStatus | undefined;
}> = (props) => {
    const { row, kind, status, open, onToggle, onRemove, notices, onUndo, disabled, idPrefix } = props;
    const { t } = useTranslation();
    const serviceLabel = t(`rowEditor.services.${row.service}.label`, row.service);
    const name = rowName(row, serviceLabel);
    const bodyId = `${idPrefix}-body`;
    const noticeText = (notice: ServiceChangeNotice) => {
        switch (notice.kind) {
            case 'group_moved':
                return t('rowEditor.notice.groupMoved', { from: notice.from, to: notice.to });
            case 'fields_dropped':
                return t('rowEditor.notice.fieldsDropped', { fields: notice.fields.join(', ') });
        }
    };

    return (
        <section className={styles.card} aria-labelledby={`${idPrefix}-name`}>
            <div className={`${styles.line} ${styles.lineLive}`}>
                <div className={styles.nameCell}>
                    <span className={styles.icon} aria-hidden="true">{serviceIcon(row.service, kind?.family, 18)}</span>
                    <div className={styles.title}>
                        <div id={`${idPrefix}-name`} className={`ui-text-ellipsis ${styles.name}`}>{name}</div>
                        <div className={`ui-text-ellipsis ${styles.summary}`}>
                            {[
                                // A row named after its service does not say the service twice.
                                ...(name === serviceLabel ? [] : [serviceLabel]),
                                hostOf(row.url) || t('rowEditor.url.empty'),
                            ].join(' · ')}
                        </div>
                    </div>
                </div>
                <Cell label={t('rowEditor.columns.group')}>
                    <span className="ui-text-ellipsis">{row.group || '—'}</span>
                </Cell>
                <RowStatusCells status={status} canUnload={Boolean(kind?.can_unload)} />
                <div className={styles.actions}>
                    <button type="button" className="ui-icon-button" aria-expanded={open} aria-controls={bodyId}
                        aria-label={t(open ? 'rowEditor.row.collapse' : 'rowEditor.row.expand')}
                        title={t(open ? 'rowEditor.row.collapse' : 'rowEditor.row.expand')}
                        onClick={onToggle}>
                        <ChevronDown size={16} className={open ? styles.chevronOpen : styles.chevronClosed} />
                    </button>
                    <button type="button" className="ui-icon-button ui-icon-button--danger" disabled={disabled}
                        aria-label={t('rowEditor.row.remove')} title={t('rowEditor.row.remove')} onClick={onRemove}>
                        <Trash2 size={16} />
                    </button>
                </div>
            </div>
            {notices.length > 0 && (
                <div className={styles.notice} role="status">
                    <Info size={14} aria-hidden="true" />
                    <span className={styles.noticeText}>{notices.map(noticeText).join(' ')}</span>
                    <button type="button" className="ui-outline-action" onClick={onUndo}>
                        <Undo2 size={14} aria-hidden="true" /> {t('rowEditor.notice.undo')}
                    </button>
                </div>
            )}
            {open && (
                <div id={bodyId} className={styles.body}>
                    <RowBlock title={t('rowEditor.blocks.connection')}>
                        <ConnectionFields {...props} />
                    </RowBlock>
                    {hasField(kind, 'model') && (
                        <RowBlock title={t('rowEditor.blocks.model')}>
                            <ModelFields {...props} />
                        </RowBlock>
                    )}
                    {hasField(kind, 'thinking') && (
                        <RowBlock title={t('rowEditor.blocks.thinking')}>
                            <ThinkingFields {...props} />
                        </RowBlock>
                    )}
                    {hasLimitFields(kind) && (
                        <RowBlock title={t('rowEditor.blocks.limits')}>
                            <LimitFields {...props} />
                        </RowBlock>
                    )}
                    <RowBlock title={t('rowEditor.blocks.operation')}>
                        <OperationFields {...props} />
                    </RowBlock>
                </div>
            )}
        </section>
    );
};

export default BackendRowCard;
