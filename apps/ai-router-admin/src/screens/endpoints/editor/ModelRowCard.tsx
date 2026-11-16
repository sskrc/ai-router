import React from 'react';
import { useTranslation } from 'react-i18next';
import { ChevronDown, PowerOff, Trash2 } from 'lucide-react';
import { ModelFields, ThinkingFields } from './LlmFields';
import { ParallelField } from './OperationFields';
import RowBlock from './RowBlock';
import { State } from './StateDot';
import { hasField } from './kinds';
import { modelName } from './serverModel';
import type { RowEditorProps } from './rowEditor';
import type { RowStatus } from '../../../api/types';
import styles from './ModelRowCard.module.css';

/**
 * One model of a server (one row of the table): what it is called, whether it is in use or in memory on the GPU,
 * and its own fields underneath: the model's id and name, what it can read, how it thinks, how many calls it
 * takes at once. What the server shares (address, key, GPU, router mode) is on the server card, not here.
 * "Unload" is asked of the router for this model alone; it needs the row to be saved as it is drawn.
 */
const ModelRowCard: React.FC<RowEditorProps & {
    open: boolean;
    onToggle: () => void;
    onRemove: () => void;
    status: RowStatus | undefined;
    /** The kind can let a model go (Ollama, a llama-server in router mode): the button is drawn. */
    unloadWay: boolean;
    /** The router holds the row as drawn, so it can be asked: the button works. */
    unloadReady: boolean;
    onUnload: () => void;
}> = (props) => {
    const { row, kind, status, open, onToggle, onRemove, disabled, idPrefix, unloadWay, unloadReady, onUnload } = props;
    const { t } = useTranslation();
    const name = modelName(row);
    const bodyId = `${idPrefix}-body`;
    const showLoaded = status?.loaded !== undefined && status.loaded !== null && (Boolean(kind?.can_unload) || row.router_mode === true);
    return (
        <section className={styles.card} aria-labelledby={`${idPrefix}-name`}>
            <div className={styles.line}>
                <div className={styles.nameCell}>
                    <div id={`${idPrefix}-name`} className={`ui-text-ellipsis ${styles.name}`}>{name || t('admin.servers.model.noName')}</div>
                    {row.label && row.model && <div className={`ui-text-ellipsis ${styles.summary}`}>{row.model}</div>}
                </div>
                <div className={styles.states}>
                    {status?.busy === true && <State tone="good">{t('admin.servers.model.inUse')}</State>}
                    {showLoaded && (
                        <State tone={status?.loaded ? 'good' : 'quiet'}>
                            {t(status?.loaded ? 'rowEditor.status.loaded' : 'rowEditor.status.unloaded')}
                        </State>
                    )}
                    {!status && <span className={styles.unsaved}>{t('admin.servers.model.unsaved')}</span>}
                </div>
                <div className={styles.actions}>
                    {unloadWay && (
                        <button type="button" className="ui-outline-action" disabled={disabled || !unloadReady}
                            title={unloadReady ? t('admin.servers.unload.button') : t('admin.servers.unload.needsSave')}
                            aria-label={t('admin.servers.unload.of', { model: name })} onClick={onUnload}>
                            <PowerOff size={14} aria-hidden="true" /> {t('admin.servers.unload.button')}
                        </button>
                    )}
                    <button type="button" className="ui-icon-button" aria-expanded={open} aria-controls={bodyId}
                        aria-label={t(open ? 'rowEditor.row.collapse' : 'rowEditor.row.expand')}
                        title={t(open ? 'rowEditor.row.collapse' : 'rowEditor.row.expand')}
                        onClick={onToggle}>
                        <ChevronDown size={16} className={open ? styles.chevronOpen : styles.chevronClosed} />
                    </button>
                    <button type="button" className="ui-icon-button ui-icon-button--danger" disabled={disabled}
                        aria-label={t('admin.servers.model.remove', { model: name })} title={t('admin.servers.model.remove', { model: name })} onClick={onRemove}>
                        <Trash2 size={16} />
                    </button>
                </div>
            </div>
            {open && (
                <div id={bodyId} className={styles.body}>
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
                    {hasField(kind, 'max_parallel') && (
                        <RowBlock title={t('rowEditor.blocks.operation')}>
                            <ParallelField {...props} />
                        </RowBlock>
                    )}
                </div>
            )}
        </section>
    );
};

export default ModelRowCard;
