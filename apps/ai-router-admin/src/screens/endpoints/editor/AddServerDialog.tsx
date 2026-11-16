import React, { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Download, LoaderCircle, Plus } from 'lucide-react';
import type { AdminApi } from '../../../api/client';
import Dialog from '../../../components/Dialog';
import RowField from '../../../components/RowField';
import { KindMark } from '../../../kinds/KindMark';
import DocLink from '../../docs/DocLink';
import GroupPicker from './GroupPicker';
import ModelChecklist, { DiscoverFailure, RouterModeNotice } from './ModelChecklist';
import { RouterModeField } from './OperationFields';
import { hasField } from './kinds';
import type { AiServiceKind, BackendRow } from './kinds';
import { isDiscoverable, isLocalAddress, keyHintKey, modelItems, newServerRows, routerModeAdvice, suggestedGroup } from './serverModel';
import { useDiscover } from './useDiscover';
import { randomUUID } from '../../../utils/randomId';
import styles from './AddServerDialog.module.css';

/**
 * Adding a chat server: its kind (already picked), the address and the key, then "fetch the models" asks the server
 * for its list, and the models checked are added as one row each, every row carrying the common fields typed here.
 * When the list cannot be fetched, or the server has none to list, the names can be typed. The rows go into the
 * form's table; the page's Save is what sends them.
 */
const AddServerDialog: React.FC<{
    api: AdminApi;
    kind: AiServiceKind;
    groups: { name: string; members: number[] }[];
    describeGroup: (name: string) => string;
    onAdd: (rows: BackendRow[]) => void;
    onClose: () => void;
}> = ({ api, kind, groups, describeGroup, onAdd, onClose }) => {
    const { t } = useTranslation();
    const discover = useDiscover(api);
    const service = kind.service;
    const [url, setUrl] = useState(kind.url_example ?? '');
    const [key, setKey] = useState('');
    const [pickedGroup, setPickedGroup] = useState<string>();
    const [routerPicked, setRouterPicked] = useState<boolean>();
    const [selected, setSelected] = useState<Set<string>>(() => new Set());
    const [typed, setTyped] = useState<string[]>([]);
    const group = pickedGroup ?? suggestedGroup(kind, url, groups);
    const answer = discover.state.phase === 'done' ? discover.state.answer : undefined;
    const advised = routerModeAdvice(answer);
    // What the server said is the form's start, not a change made for the person: they may set it either way.
    const routerOn = hasField(kind, 'router_mode') && (routerPicked ?? advised);
    const items = modelItems(answer?.models ?? [], [], typed);
    const chosen = [...selected].filter((id) => items.some((item) => item.id === id));
    const local = isLocalAddress(url);
    const ask = () => {
        if (!isDiscoverable(service) || !url.trim()) return;
        setSelected(new Set());
        setTyped([]);
        discover.run({ service, url: url.trim(), ...(key ? { api_key: key } : {}) });
    };
    const add = () => {
        const common: BackendRow = { service, url: url.trim(), group: group.trim() || (kind.default_group ?? 'gpu1') };
        if (key) common.api_key = key;
        if (routerOn) common.router_mode = true;
        onAdd(newServerRows(common, chosen, randomUUID));
    };
    return (
        <Dialog wide title={t('admin.servers.add.title', { kind: t(`admin.kinds.services.${service}.label`, service) })} onClose={onClose}
            footer={(
                <>
                    <button type="button" className="ui-secondary-action" onClick={onClose}>{t('admin.common.cancel')}</button>
                    <button type="button" className="ui-primary-action" disabled={chosen.length === 0 || !url.trim()} onClick={add}>
                        <Plus size={16} aria-hidden="true" /> {t('admin.servers.add.submit', { count: chosen.length })}
                    </button>
                </>
            )}>
            <div className={styles.form}>
                <p className={styles.lead}>
                    <KindMark service={service} size={16} /> {t(`admin.servers.add.lead.${service}`)}
                </p>
                <p className={styles.spec}><DocLink service={service}>{t('admin.docs.specLink')}</DocLink></p>
                <div className={styles.fields}>
                    <RowField wide label={t('rowEditor.fields.url')} htmlFor="add-server-url"
                        hint={service === 'openai' ? t(local ? 'admin.servers.add.urlHintLocal' : 'admin.servers.add.urlHintPublic') : t(`admin.servers.add.urlHint.${service}`)}>
                        <input id="add-server-url" type="text" className="ui-input" value={url} placeholder={kind.url_example}
                            onChange={(e) => setUrl(e.target.value)}
                            onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing) { e.preventDefault(); ask(); } }} />
                    </RowField>
                    <RowField wide label={t('rowEditor.fields.apiKey')} htmlFor="add-server-key" hint={t(keyHintKey(service, url))}>
                        <input id="add-server-key" type="password" autoComplete="off" className="ui-input" value={key}
                            placeholder={t('rowEditor.apiKey.placeholder')} onChange={(e) => setKey(e.target.value)}
                            onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing) { e.preventDefault(); ask(); } }} />
                    </RowField>
                    <RowField label={t('rowEditor.fields.group')} htmlFor="add-server-group" hint={t('rowEditor.group.hint')}>
                        <GroupPicker id="add-server-group" value={group} groups={groups} describe={describeGroup} disabled={false} onChange={setPickedGroup} />
                    </RowField>
                    <RouterModeField row={{ service, url, group, ...(routerOn ? { router_mode: true } : {}) }} kind={kind} disabled={false} idPrefix="add-server"
                        onPatch={(patch) => setRouterPicked(patch.router_mode === true)} />
                </div>

                <div className={styles.fetchRow}>
                    <button type="button" className="ui-primary-action" disabled={!url.trim() || discover.state.phase === 'loading'} onClick={ask}>
                        {discover.state.phase === 'loading'
                            ? <LoaderCircle size={16} className={styles.spin} aria-hidden="true" />
                            : <Download size={16} aria-hidden="true" />} {t('admin.servers.discover.fetch')}
                    </button>
                    <span className={styles.fetchHint}>{discover.state.phase === 'loading' ? t('admin.servers.discover.loading') : t('admin.servers.discover.fetchHint')}</span>
                </div>

                {discover.state.phase === 'failed' && <DiscoverFailure error={discover.state.error} />}
                {answer?.router_mode === true && (
                    <RouterModeNotice note={answer.note}>
                        {hasField(kind, 'router_mode') && <span>{t(routerOn ? 'admin.servers.routerMode.startedOn' : 'admin.servers.routerMode.leftOff')}</span>}
                    </RouterModeNotice>
                )}
                {answer && answer.router_mode !== true && answer.note && <div className="ui-field-hint">{answer.note}</div>}
                {answer && answer.models.length === 0 && <div className="ui-field-hint">{t('admin.servers.discover.empty')}</div>}

                <ModelChecklist idPrefix="add-server-list" items={items} selected={selected} onChange={setSelected}
                    onType={(ids) => { setTyped((previous) => [...previous, ...ids]); setSelected((previous) => new Set([...previous, ...ids])); }} />
                <div className="ui-field-hint">{t('admin.servers.add.afterwards')}</div>
            </div>
        </Dialog>
    );
};

export default AddServerDialog;
