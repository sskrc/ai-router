import React from 'react';
import { useTranslation } from 'react-i18next';
import { ChevronDown, Info, Trash2, Undo2 } from 'lucide-react';
import { KindMark, PlaceTag } from '../../../kinds/KindMark';
import { placeOf } from '../../../kinds/catalog';
import type { AdminApi } from '../../../api/client';
import type { RowStatus } from '../../../api/types';
import ConnectionFields from './ConnectionFields';
import LimitFields from './LimitFields';
import { ModelFields } from './LlmFields';
import OperationFields, { RouterModeField } from './OperationFields';
import RowBlock from './RowBlock';
import ServerModels from './ServerModels';
import { State } from './StateDot';
import { hostOf } from './endpointRows';
import type { ServiceChangeNotice } from './endpointRows';
import { hasField, hasLimitFields } from './kinds';
import type { AiServiceKind, BackendRow } from './kinds';
import { isMixed, modelsOf, patchServer, rowsOf, statusOfServer } from './serverModel';
import type { Server } from './serverModel';
import DocLink from '../../docs/DocLink';
import { latencyText } from '../../../utils/format';
import styles from './ServerCard.module.css';

const LIVENESS_TONE = { up: 'good', down: 'bad', unknown: 'quiet' } as const;

/**
 * One server: where it is (address, whether this machine, another one or an outside service), whether it answers
 * and how fast, and what its rows share (kind, GPU, address, key, router mode). The state is of the address, so
 * it is the server's; what a model is doing (in use, in memory) is on the model's row. A chat server holds a row
 * per model; any other kind is a server with the one row and no models, drawn in the same card. The fields typed
 * here are written to every row of the server.
 */
const ServerCard: React.FC<{
    api: AdminApi;
    idPrefix: string;
    server: Server;
    rows: readonly BackendRow[];
    saved: readonly BackendRow[];
    kind: AiServiceKind | undefined;
    statuses: ReadonlyMap<string, RowStatus>;
    disabled: boolean;
    open: boolean;
    /** Left out where the card is always open (in a dialog): there is nothing to fold. */
    onToggle?: () => void;
    openModels: ReadonlySet<string>;
    onToggleModel: (key: string) => void;
    onRows: (rows: BackendRow[]) => void;
    onRemove: () => void;
    onChangeKind: () => void;
    onUnload: (row: BackendRow) => void;
    notices: ServiceChangeNotice[];
    onUndo: () => void;
    keyNeeded: boolean;
    groups: { name: string; members: number[] }[];
    describeGroup: (name: string) => string;
}> = (props) => {
    const { api, idPrefix, server, rows, saved, kind, statuses, disabled, open, onToggle, openModels, onToggleModel, onRows, onRemove, onChangeKind, onUnload, notices, onUndo, keyNeeded, groups, describeGroup } = props;
    const { t } = useTranslation();
    const members = rowsOf(rows, server);
    const first = members[0];
    const status = statusOfServer(rows, server, statuses);
    const serviceLabel = t(`admin.kinds.services.${server.service}.label`, server.service);
    const host = hostOf(first.url) || t('rowEditor.url.empty');
    const count = modelsOf(rows, server).length;
    const bodyId = `${idPrefix}-body`;
    const commonProps = {
        row: first,
        kind,
        disabled,
        idPrefix,
        onPatch: (patch: Partial<BackendRow>, drop: (keyof BackendRow)[] = []) => onRows(patchServer(rows, server, patch, drop)),
    };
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
            <div className={styles.line}>
                <div className={styles.nameCell}>
                    <span className={styles.icon} aria-hidden="true"><KindMark service={server.service} size={18} /></span>
                    <div className={styles.title}>
                        <div id={`${idPrefix}-name`} className={`ui-text-ellipsis ${styles.name}`}>{host}</div>
                        <div className={`ui-text-ellipsis ${styles.summary}`}>
                            {[serviceLabel, ...(server.llm ? [t('admin.servers.models.count', { count })] : [])].join(' · ')}
                        </div>
                    </div>
                </div>
                <div className={styles.facts}>
                    <PlaceTag place={placeOf(server.service, status?.reach)} />
                    {status ? (
                        <State tone={LIVENESS_TONE[status.liveness]} title={status.error ?? undefined}>
                            {t(`rowEditor.status.liveness.${status.liveness}`)}
                            {status.liveness === 'up' && status.latency_ms !== null && <span className={styles.latency}>{latencyText(status.latency_ms)}</span>}
                        </State>
                    ) : (
                        <span className={styles.unsaved}>{t('rowEditor.status.unsaved')}</span>
                    )}
                </div>
                <div className={styles.actions}>
                    {onToggle && (
                        <button type="button" className="ui-icon-button" aria-expanded={open} aria-controls={bodyId}
                            aria-label={t(open ? 'rowEditor.row.collapse' : 'rowEditor.row.expand')}
                            title={t(open ? 'rowEditor.row.collapse' : 'rowEditor.row.expand')}
                            onClick={onToggle}>
                            <ChevronDown size={16} className={open ? styles.chevronOpen : styles.chevronClosed} />
                        </button>
                    )}
                    <button type="button" className="ui-icon-button ui-icon-button--danger" disabled={disabled}
                        aria-label={t(server.llm ? 'admin.servers.remove' : 'rowEditor.row.remove')} title={t(server.llm ? 'admin.servers.remove' : 'rowEditor.row.remove')} onClick={onRemove}>
                        <Trash2 size={16} />
                    </button>
                </div>
            </div>
            {status?.liveness === 'down' && status.error && <div className={styles.downNote}>{status.error}</div>}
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
                    <p className={styles.spec}><DocLink service={server.service}>{t('admin.docs.specLink')}</DocLink></p>
                    <RowBlock title={t('rowEditor.blocks.connection')}>
                        <ConnectionFields {...commonProps} groups={groups} describeGroup={describeGroup} onChangeKind={onChangeKind}
                            keyNeeded={keyNeeded} mixedGroup={server.llm && isMixed(rows, server, 'group')} />
                    </RowBlock>
                    {server.llm ? (
                        <>
                            {hasField(kind, 'router_mode') && (
                                <RowBlock title={t('rowEditor.blocks.operation')}>
                                    <RouterModeField {...commonProps} />
                                </RowBlock>
                            )}
                            <RowBlock title={t('admin.servers.models.title')}>
                                <ServerModels api={api} idPrefix={idPrefix} server={server} rows={rows} saved={saved} kind={kind} statuses={statuses}
                                    disabled={disabled} openModels={openModels} onToggleModel={onToggleModel} onRows={onRows} onUnload={onUnload} />
                            </RowBlock>
                        </>
                    ) : (
                        <>
                            {hasField(kind, 'model') && (
                                <RowBlock title={t('rowEditor.blocks.model')}>
                                    <ModelFields {...commonProps} />
                                </RowBlock>
                            )}
                            {hasLimitFields(kind) && (
                                <RowBlock title={t('rowEditor.blocks.limits')}>
                                    <LimitFields {...commonProps} />
                                </RowBlock>
                            )}
                            {(hasField(kind, 'max_parallel') || hasField(kind, 'router_mode')) && (
                                <RowBlock title={t('rowEditor.blocks.operation')}>
                                    <OperationFields {...commonProps} />
                                </RowBlock>
                            )}
                        </>
                    )}
                </div>
            )}
        </section>
    );
};

export default ServerCard;
