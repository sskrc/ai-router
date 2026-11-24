import React, { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { isImeComposing } from '../../../components/ime';
import { CheckCheck, Info, Plus, Search, SquareX, TriangleAlert } from 'lucide-react';
import { AdminApiError } from '../../../api/client';
import { discoverErrorKey, filterModels, typedModels, withAll } from './serverModel';
import type { ModelItem } from './serverModel';
import styles from './ModelChecklist.module.css';

/** The most lines drawn at once: a cloud lists hundreds of models, and a search narrows them. */
export const SHOWN_AT_MOST = 300;
/** Under this many models the search box is not worth its room. */
const SEARCH_FROM = 8;

/**
 * The models of a server as a checklist: each with its box, its window and images where the server's list says them
 * (model-facts-from-backend-2026-11-22.md), the ones the server holds in memory marked, the ones
 * the table has but the server no longer lists said so. A search narrows the list; select all and clear act on
 * what the search shows. Models the server does not list can be typed in by hand, which is also the way when the
 * list could not be fetched. The checks are the caller's (`selected`); this draws them and says what changed.
 */
const ModelChecklist: React.FC<{
    idPrefix: string;
    items: readonly ModelItem[];
    selected: ReadonlySet<string>;
    onChange: (selected: Set<string>) => void;
    /** Models typed by hand: the caller adds them to the items and checks them. */
    onType: (ids: string[]) => void;
    disabled?: boolean;
}> = ({ idPrefix, items, selected, onChange, onType, disabled = false }) => {
    const { t } = useTranslation();
    const [query, setQuery] = useState('');
    const [typed, setTyped] = useState('');
    const shown = filterModels(items, query);
    const drawn = shown.slice(0, SHOWN_AT_MOST);
    const known = items.map((item) => item.id);
    const add = () => {
        const ids = typedModels(typed, known);
        if (ids.length) onType(ids);
        setTyped('');
    };
    const chosen = items.filter((item) => selected.has(item.id)).length;
    return (
        <div className={styles.list}>
            {items.length > 0 && (
                <>
                    <div className={styles.tools}>
                        {items.length >= SEARCH_FROM && (
                            <div className={styles.search}>
                                <Search size={14} aria-hidden="true" />
                                <input id={`${idPrefix}-search`} type="search" className="ui-input" disabled={disabled} value={query}
                                    aria-label={t('admin.servers.list.search')} placeholder={t('admin.servers.list.search')}
                                    onChange={(e) => setQuery(e.target.value)} />
                            </div>
                        )}
                        <button type="button" className="ui-outline-action" disabled={disabled || shown.length === 0} onClick={() => onChange(withAll(selected, shown.map((item) => item.id), true))}>
                            <CheckCheck size={14} aria-hidden="true" /> {t('admin.servers.list.selectAll')}
                        </button>
                        <button type="button" className="ui-outline-action" disabled={disabled || shown.length === 0} onClick={() => onChange(withAll(selected, shown.map((item) => item.id), false))}>
                            <SquareX size={14} aria-hidden="true" /> {t('admin.servers.list.clearAll')}
                        </button>
                    </div>
                    <div className={styles.count} role="status" aria-live="polite">
                        {t('admin.servers.list.count', { chosen, total: items.length })}
                        {query.trim() !== '' && ` ${t('admin.servers.list.matching', { count: shown.length })}`}
                    </div>
                    <ul className={styles.items} aria-label={t('admin.servers.list.label')}>
                        {drawn.map((item) => (
                            <li key={item.id} className={`${styles.item} ${item.current && !item.listed ? styles.gone : ''}`}>
                                <label className={styles.itemLabel}>
                                    <input type="checkbox" disabled={disabled} checked={selected.has(item.id)}
                                        onChange={() => onChange(withAll(selected, [item.id], !selected.has(item.id)))} />
                                    <span className={`ui-text-ellipsis ${styles.modelId}`} title={item.id}>{item.id}</span>
                                </label>
                                <span className={styles.badges}>
                                    {item.context_length !== undefined && <span className={styles.badge}>{t('admin.servers.list.window', { tokens: item.context_length.toLocaleString() })}</span>}
                                    {item.images === true && <span className={styles.badge}>{t('admin.servers.list.images')}</span>}
                                    {item.loaded === true && <span className={`${styles.badge} ${styles.badgeLoaded}`}>{t('admin.servers.list.loaded')}</span>}
                                    {item.current && item.listed && <span className={styles.badge}>{t('admin.servers.list.registered')}</span>}
                                    {item.manual && <span className={styles.badge}>{t('admin.servers.list.manual')}</span>}
                                    {item.current && !item.listed && (
                                        <span className={`${styles.badge} ${styles.badgeGone}`}>
                                            <TriangleAlert size={11} aria-hidden="true" /> {t('admin.servers.list.gone')}
                                        </span>
                                    )}
                                </span>
                            </li>
                        ))}
                        {drawn.length === 0 && <li className={styles.none}>{t('admin.servers.list.noMatch')}</li>}
                    </ul>
                    {shown.length > drawn.length && <div className={styles.more}>{t('admin.servers.list.more', { count: shown.length - drawn.length })}</div>}
                </>
            )}
            <div className={styles.manual}>
                <label className="ui-field-label" htmlFor={`${idPrefix}-typed`}>{t('admin.servers.list.typeLabel')}</label>
                <div className={styles.manualRow}>
                    <input id={`${idPrefix}-typed`} type="text" className="ui-input" disabled={disabled} value={typed}
                        placeholder={t('admin.servers.list.typePlaceholder')}
                        onChange={(e) => setTyped(e.target.value)}
                        onKeyDown={(e) => { if (e.key === 'Enter' && !isImeComposing(e)) { e.preventDefault(); add(); } }} />
                    <button type="button" className="ui-outline-action" disabled={disabled || typedModels(typed, known).length === 0} onClick={add}>
                        <Plus size={14} aria-hidden="true" /> {t('admin.servers.list.typeAdd')}
                    </button>
                </div>
                <div className="ui-field-hint">{t('admin.servers.list.typeHint')}</div>
            </div>
        </div>
    );
};

/** Why the list could not be fetched, and what to do next; the router's own sentence is kept under it. */
export const DiscoverFailure: React.FC<{ error: AdminApiError }> = ({ error }) => {
    const { t } = useTranslation();
    return (
        <div className={styles.failure} role="alert">
            <TriangleAlert size={16} aria-hidden="true" className={styles.failureIcon} />
            <div className={styles.failureText}>
                <span>{t(discoverErrorKey(error))}</span>
                {error.detail && <code className={styles.detail}>{error.detail}</code>}
                <span className={styles.fallback}>{t('admin.servers.discover.manualWay')}</span>
            </div>
        </div>
    );
};

/** Said when the server answers that it is a llama.cpp router: the model switching (and so the unload) can be used. */
export const RouterModeNotice: React.FC<{ note?: string; children?: React.ReactNode }> = ({ note, children }) => {
    const { t } = useTranslation();
    return (
        <div className={styles.notice} role="status">
            <Info size={14} aria-hidden="true" className={styles.noticeIcon} />
            <div className={styles.noticeText}>
                <span>{t('admin.servers.routerMode.found')}</span>
                {note && <span>{note}</span>}
                {children}
            </div>
        </div>
    );
};

export default ModelChecklist;
