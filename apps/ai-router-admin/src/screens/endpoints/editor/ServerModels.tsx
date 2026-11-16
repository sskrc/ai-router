import React, { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Download, ListPlus, LoaderCircle, Plus, X } from 'lucide-react';
import type { AdminApi } from '../../../api/client';
import ModelChecklist, { DiscoverFailure, RouterModeNotice } from './ModelChecklist';
import ModelRowCard from './ModelRowCard';
import { applySelection, canUnloadRow, discoverRequestFor, modelItems, modelsOf } from './serverModel';
import type { Server } from './serverModel';
import { useDiscover } from './useDiscover';
import type { BackendRow, AiServiceKind } from './kinds';
import type { RowStatus } from '../../../api/types';
import { randomUUID } from '../../../utils/randomId';
import styles from './ServerModels.module.css';

/**
 * The models of a chat server inside its card: a row for each model the table has, and the way to change which
 * models there are. "Fetch the models again" asks the server for its list and shows it as a checklist with the
 * models the table has already checked; checking a new one adds a row with the server's common fields, clearing
 * one takes its row out. Nothing is saved until the page's own Save: the checklist writes to the table the form
 * holds, and the table is saved as a whole.
 */
const ServerModels: React.FC<{
    api: AdminApi;
    idPrefix: string;
    server: Server;
    rows: readonly BackendRow[];
    saved: readonly BackendRow[];
    kind: AiServiceKind | undefined;
    statuses: ReadonlyMap<string, RowStatus>;
    disabled: boolean;
    openModels: ReadonlySet<string>;
    onToggleModel: (key: string) => void;
    onRows: (rows: BackendRow[]) => void;
    onUnload: (row: BackendRow) => void;
}> = ({ api, idPrefix, server, rows, saved, kind, statuses, disabled, openModels, onToggleModel, onRows, onUnload }) => {
    const { t } = useTranslation();
    const discover = useDiscover(api);
    const [panel, setPanel] = useState(false);
    const [selected, setSelected] = useState<Set<string>>(() => new Set());
    const [typed, setTyped] = useState<string[]>([]);
    const current = modelsOf(rows, server);
    const first = rows[server.indices[0]];
    const answer = discover.state.phase === 'done' ? discover.state.answer : undefined;
    const items = modelItems(answer?.models ?? [], current, typed);
    const added = [...selected].filter((model) => !current.includes(model)).length;
    const removed = current.filter((model) => !selected.has(model)).length;

    const open = (fetch: boolean) => {
        setPanel(true);
        setSelected(new Set(current));
        setTyped([]);
        discover.reset();
        if (!fetch) return;
        const request = discoverRequestFor(rows, server, saved);
        if (request) discover.run(request);
    };
    const close = () => {
        setPanel(false);
        discover.reset();
        setTyped([]);
    };
    const apply = () => {
        onRows(applySelection(rows, server, selected, randomUUID));
        close();
    };
    const canAsk = discoverRequestFor(rows, server, saved) !== undefined;

    return (
        <div className={styles.models}>
            <div className={styles.toolbar}>
                <span className={styles.total}>{t('admin.servers.models.total', { count: current.length })}</span>
                <button type="button" className="ui-outline-action" disabled={disabled || !canAsk || discover.state.phase === 'loading'} onClick={() => open(true)}>
                    <Download size={14} aria-hidden="true" /> {t('admin.servers.models.fetchAgain')}
                </button>
                {!panel && (
                    <button type="button" className="ui-outline-action" disabled={disabled} onClick={() => open(false)}>
                        <ListPlus size={14} aria-hidden="true" /> {t('admin.servers.models.typeIn')}
                    </button>
                )}
            </div>
            {!canAsk && <div className="ui-field-hint">{t('admin.servers.models.needUrl')}</div>}

            {panel && (
                <div className={styles.panel} aria-label={t('admin.servers.models.panel')} role="group">
                    {discover.state.phase === 'loading' && (
                        <div className={styles.loading} role="status"><LoaderCircle size={14} className={styles.spin} aria-hidden="true" /> {t('admin.servers.discover.loading')}</div>
                    )}
                    {discover.state.phase === 'failed' && <DiscoverFailure error={discover.state.error} />}
                    {answer?.router_mode === true && (
                        <RouterModeNotice note={answer.note}>
                            {first.router_mode !== true && kind?.fields.includes('router_mode') && (
                                <button type="button" className={`ui-outline-action ${styles.inlineButton}`} disabled={disabled}
                                    onClick={() => onRows(rows.map((row, index) => (server.indices.includes(index) ? { ...row, router_mode: true } : row)))}>
                                    {t('admin.servers.routerMode.enable')}
                                </button>
                            )}
                        </RouterModeNotice>
                    )}
                    {answer && answer.router_mode !== true && answer.note && <div className="ui-field-hint">{answer.note}</div>}
                    <ModelChecklist idPrefix={`${idPrefix}-list`} items={items} selected={selected} disabled={disabled}
                        onChange={setSelected}
                        onType={(ids) => { setTyped((previous) => [...previous, ...ids]); setSelected((previous) => new Set([...previous, ...ids])); }} />
                    {removed > 0 && <div className={styles.warn} role="status">{t('admin.servers.models.willRemove', { count: removed })}</div>}
                    <div className={styles.panelFoot}>
                        <span className={styles.diff}>{t('admin.servers.models.diff', { added, removed })}</span>
                        <button type="button" className="ui-secondary-action" onClick={close}><X size={14} aria-hidden="true" /> {t('admin.servers.models.close')}</button>
                        <button type="button" className="ui-primary-action" disabled={disabled || (added === 0 && removed === 0)} onClick={apply}>
                            <Plus size={14} aria-hidden="true" /> {t('admin.servers.models.apply')}
                        </button>
                    </div>
                </div>
            )}

            <div className={styles.rows}>
                {server.indices.map((index, at) => {
                    const row = rows[index];
                    const key = row.id ?? `${row.service}|${row.model ?? ''}|${index}`;
                    const status = row.id ? statuses.get(row.id) : undefined;
                    const unloadWay = row.service === 'ollama' || (row.service === 'openai' && row.router_mode === true);
                    return (
                        <ModelRowCard
                            key={key}
                            idPrefix={`${idPrefix}-m${at}`}
                            row={row}
                            kind={kind}
                            status={status}
                            disabled={disabled}
                            open={openModels.has(key)}
                            onToggle={() => onToggleModel(key)}
                            onRemove={() => onRows(rows.filter((_, i) => i !== index))}
                            onPatch={(patch, drop = []) => onRows(rows.map((one, i) => {
                                if (i !== index) return one;
                                const merged: BackendRow = { ...one, ...patch };
                                for (const field of drop) delete merged[field];
                                return merged;
                            }))}
                            unloadWay={unloadWay}
                            unloadReady={canUnloadRow(row, saved)}
                            onUnload={() => onUnload(row)}
                        />
                    );
                })}
                {server.indices.length === 0 && <p className={styles.none}>{t('admin.servers.models.none')}</p>}
            </div>
        </div>
    );
};

export default ServerModels;
