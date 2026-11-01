import React from 'react';
import { useTranslation } from 'react-i18next';
import type { RowStatus } from '../../../api/types';
import styles from './RowStatusCells.module.css';

type Tone = 'good' | 'bad' | 'quiet';

const TONE: Record<Tone, string> = {
    good: styles.good,
    bad: styles.bad,
    quiet: styles.quiet,
};

const LIVENESS_TONE: Record<RowStatus['liveness'], Tone> = { up: 'good', down: 'bad', unknown: 'quiet' };

/**
 * One cell of the rows' table. The label is the column's heading: hidden on a
 * wide screen (the table's head says it) but read out, and shown above the
 * value on a narrow one, where the cells wrap.
 */
export const Cell: React.FC<{ label: string; className?: string; children: React.ReactNode }> = ({ label, className, children }) => (
    <div className={`${styles.cell} ${className ?? ''}`}>
        <span className={styles.cellLabel}>{label}</span>
        <span className={styles.cellValue}>{children}</span>
    </div>
);

/** A state with its dot. */
export const State: React.FC<{ tone: Tone; title?: string; children: React.ReactNode }> = ({ tone, title, children }) => (
    <span className={`${styles.state} ${TONE[tone]}`} title={title}>
        <span className={styles.dot} aria-hidden="true" />
        {children}
    </span>
);

const None: React.FC = () => <span className={styles.none}>—</span>;

/**
 * The row's state as two cells of its line (W "行ごとの状態を出す"): can it be
 * reached, is its model loaded. A cell that does not apply (no model to
 * unload) is a dash. A row not saved yet has no state; one cell across the
 * two says so.
 */
const RowStatusCells: React.FC<{
    status: RowStatus | undefined;
    canUnload: boolean;
}> = ({ status, canUnload }) => {
    const { t } = useTranslation();
    if (!status) {
        return (
            <Cell label={t('rowEditor.columns.liveness')} className={styles.cellUnsaved}>
                <span className={styles.none}>{t('rowEditor.status.unsaved')}</span>
            </Cell>
        );
    }
    return (
        <>
            <Cell label={t('rowEditor.columns.liveness')}>
                <State tone={LIVENESS_TONE[status.liveness]} title={status.error ?? undefined}>
                    {t(`rowEditor.status.liveness.${status.liveness}`)}
                </State>
            </Cell>
            <Cell label={t('rowEditor.columns.loaded')}>
                {canUnload && status.loaded !== null ? (
                    <State tone={status.loaded ? 'good' : 'quiet'}>
                        {t(status.loaded ? 'rowEditor.status.loaded' : 'rowEditor.status.unloaded')}
                    </State>
                ) : <None />}
            </Cell>
        </>
    );
};

export default RowStatusCells;
