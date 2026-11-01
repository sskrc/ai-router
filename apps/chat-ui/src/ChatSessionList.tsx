/**
 * The conversation list beside the chat.
 *
 * A column on the desktop, a drawer below the compact breakpoint. Which of
 * the two is a question about width, so it is answered by `.sessions` and
 * one `@media` block in the module — never by a ternary on `isMobile`
 * (responsive-css-single-mechanism).
 */

import React, { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Check, MessageSquare, Pencil, Pin, PinOff, Plus, Search, Settings, Trash2, X } from 'lucide-react';
import ConfirmDialog from '@rag-system/ui-kit/components/ConfirmDialog';
import { useIsMobile } from '@rag-system/ui-kit/hooks/useIsMobile';
import { useModalLayer } from '@rag-system/ui-kit/hooks/useModalLayer';
import ChatInstructionsDialog from './ChatInstructionsDialog';
import { useChatTransport } from './chatTransport';
import type { ChatSearchHit, ChatSessionSummary } from './chatSessionsApi';
import styles from './ChatSessionList.module.css';

/** How long typing has to pause before the search asks the server. */
const SEARCH_DEBOUNCE_MS = 250;

interface ChatSessionListProps {
    sessions: ChatSessionSummary[];
    activeId: string | null;
    /** Drawer state; ignored by the desktop column, which is always shown. */
    open: boolean;
    /** A drawer at every width (the editor's chat panel), not only below the compact breakpoint. */
    alwaysDrawer?: boolean;
    onClose: () => void;
    onSelect: (id: string) => void;
    onNew: () => void;
    onRename: (id: string, title: string) => void;
    onTogglePin: (id: string, pinned: boolean) => void;
    /** Called once the user has confirmed in the dialog this list owns, or
        straight away on Shift+click. */
    onDelete: (id: string) => void;
}

const ChatSessionList: React.FC<ChatSessionListProps> = ({
    sessions,
    activeId,
    open,
    alwaysDrawer,
    onClose,
    onSelect,
    onNew,
    onRename,
    onTogglePin,
    onDelete,
}) => {
    const { t } = useTranslation();
    const transport = useChatTransport();
    // Below COMPACT the list is a drawer over the thread (the module's
    // `.sessions`): a modal dialog while open, inert while closed, since
    // closed it is only moved off the screen. Above it, a column of the page.
    const isDrawerWidth = useIsMobile() || Boolean(alwaysDrawer);
    const drawerOpen = isDrawerWidth && open;
    const drawerLayerRef = useModalLayer('all', { onEscape: onClose });
    useEffect(() => {
        if (open && !isDrawerWidth) onClose();
    }, [isDrawerWidth, open, onClose]);
    const [renamingId, setRenamingId] = useState<string | null>(null);
    const [draftTitle, setDraftTitle] = useState('');
    const renameInputRef = useRef<HTMLInputElement | null>(null);
    const [pendingDelete, setPendingDelete] = useState<ChatSessionSummary | null>(null);
    const [instructionsOpen, setInstructionsOpen] = useState(false);
    // What is in the box, and what was last settled on: a Japanese word is
    // still being composed while the box already holds its kana, and asking
    // the server about half a word is noise.
    const [searchText, setSearchText] = useState('');
    const [searchQuery, setSearchQuery] = useState('');
    const composingRef = useRef(false);
    const [searchResult, setSearchResult] = useState<{ query: string; hits: ChatSearchHit[] } | null>(null);

    useEffect(() => {
        const query = searchQuery.trim();
        if (!query) return undefined;
        const controller = new AbortController();
        const timer = window.setTimeout(() => {
            transport.searchSessions(query, controller.signal)
                .then((hits) => setSearchResult({ query, hits }))
                .catch(() => {
                    if (!controller.signal.aborted) setSearchResult({ query, hits: [] });
                });
        }, SEARCH_DEBOUNCE_MS);
        return () => {
            window.clearTimeout(timer);
            controller.abort();
        };
    }, [searchQuery, transport]);

    const searching = searchQuery.trim().length > 0;
    // Only the answer to what is in the box now; an older one is not shown.
    const hits = searching && searchResult?.query === searchQuery.trim() ? searchResult.hits : null;

    useEffect(() => {
        if (renamingId) renameInputRef.current?.focus();
    }, [renamingId]);

    const beginRename = (session: ChatSessionSummary) => {
        setRenamingId(session.id);
        setDraftTitle(session.title);
    };

    const commitRename = () => {
        if (!renamingId) return;
        const title = draftTitle.trim();
        if (title) onRename(renamingId, title);
        setRenamingId(null);
    };

    return (
        <>
            {/* Only ever visible under the drawer; the desktop column has no
                scrim because it takes no space from the thread. */}
            <div
                className={`${styles.scrim}${open ? ` ${styles.scrimOpen}` : ''}${alwaysDrawer ? ` ${styles.scrimEmbedded}` : ''}`}
                onClick={onClose}
                aria-hidden="true"
                data-modal-backdrop
            />
            <aside
                ref={drawerOpen ? drawerLayerRef : undefined}
                role={drawerOpen ? 'dialog' : undefined}
                aria-modal={drawerOpen ? true : undefined}
                className={`${styles.sessions} glass${open ? ` ${styles.sessionsOpen}` : ''}${alwaysDrawer ? ` ${styles.sessionsEmbedded}` : ''}`}
                aria-label={t('chat.sessions.title')}
                inert={isDrawerWidth && !open}
            >
                <div className={styles.sessionsHeader}>
                    <button type="button" className="chat-sessions-new" onClick={onNew}>
                        <Plus size={16} />
                        <span>{t('chat.sessions.new')}</span>
                    </button>
                    <button
                        type="button"
                        className={`ui-icon-button ${styles.close}${alwaysDrawer ? ` ${styles.closeEmbedded}` : ''}`}
                        onClick={onClose}
                        aria-label={t('common.close')}
                    >
                        <X size={18} />
                    </button>
                </div>

                <label className={styles.sessionsSearch}>
                    <Search size={14} aria-hidden="true" className={styles.searchIcon} />
                    <input
                        type="search"
                        className={`glass-input ${styles.searchInput}`}
                        value={searchText}
                        placeholder={t('chat.sessions.searchPlaceholder')}
                        aria-label={t('chat.sessions.search')}
                        onChange={(event) => {
                            setSearchText(event.target.value);
                            if (!composingRef.current) setSearchQuery(event.target.value);
                        }}
                        onCompositionStart={() => {
                            composingRef.current = true;
                        }}
                        onCompositionEnd={(event) => {
                            composingRef.current = false;
                            setSearchQuery(event.currentTarget.value);
                        }}
                        onKeyDown={(event) => {
                            if (event.key === 'Escape' && searchText) {
                                event.stopPropagation();
                                setSearchText('');
                                setSearchQuery('');
                            }
                        }}
                    />
                </label>

                {searching ? (
                    <ul className={styles.list} aria-busy={hits === null}>
                        {hits !== null && hits.length === 0 && (
                            <li className={styles.empty}>{t('chat.sessions.noMatches')}</li>
                        )}
                        {(hits ?? []).map((hit) => (
                            <li
                                key={hit.session_id}
                                className={`chat-session-row${hit.session_id === activeId ? ' is-active' : ''}`}
                            >
                                <button
                                    type="button"
                                    className={styles.rowOpen}
                                    onClick={() => onSelect(hit.session_id)}
                                    title={hit.title.trim() || t('chat.sessions.untitled')}
                                >
                                    <Search size={14} className={styles.rowIcon} />
                                    <span className={styles.rowText}>
                                        <span className={`${styles.rowTitle} ui-text-ellipsis`}>
                                            {hit.title.trim() || t('chat.sessions.untitled')}
                                        </span>
                                        <span className={styles.sessionSnippet}>{hit.snippet}</span>
                                    </span>
                                </button>
                            </li>
                        ))}
                    </ul>
                ) : (
                <ul className={styles.list}>
                    {sessions.length === 0 && (
                        <li className={styles.empty}>{t('chat.sessions.empty')}</li>
                    )}
                    {sessions.map((session) => {
                        const isActive = session.id === activeId;
                        const title = session.title.trim() || t('chat.sessions.untitled');
                        return (
                            <li
                                key={session.id}
                                className={`chat-session-row${isActive ? ' is-active' : ''}`}
                            >
                                {renamingId === session.id ? (
                                    <form
                                        className={styles.sessionRename}
                                        onSubmit={(event) => {
                                            event.preventDefault();
                                            commitRename();
                                        }}
                                    >
                                        <input
                                            ref={renameInputRef}
                                            className="glass-input"
                                            value={draftTitle}
                                            maxLength={200}
                                            onChange={(event) => setDraftTitle(event.target.value)}
                                            onBlur={commitRename}
                                            onKeyDown={(event) => {
                                                if (event.key === 'Escape') setRenamingId(null);
                                            }}
                                        />
                                        <button
                                            type="submit"
                                            className="ui-icon-button"
                                            aria-label={t('common.save')}
                                        >
                                            <Check size={16} />
                                        </button>
                                    </form>
                                ) : (
                                    <>
                                        <button
                                            type="button"
                                            className={styles.rowOpen}
                                            onClick={() => onSelect(session.id)}
                                            title={title}
                                        >
                                            <MessageSquare size={14} className={styles.rowIcon} />
                                            <span className={styles.rowText}>
                                                <span className={`${styles.rowTitle} ui-text-ellipsis`}>
                                                    {title}
                                                </span>
                                                {session.preview && (
                                                    <span className={`${styles.rowPreview} ui-text-ellipsis`}>
                                                        {session.preview}
                                                    </span>
                                                )}
                                            </span>
                                        </button>
                                        <span className="chat-session-actions">
                                            <button
                                                type="button"
                                                className={`ui-icon-button${session.pinned ? ' is-active' : ''}`}
                                                onClick={() => onTogglePin(session.id, !session.pinned)}
                                                aria-label={session.pinned
                                                    ? t('chat.sessions.unpin')
                                                    : t('chat.sessions.pin')}
                                                title={session.pinned
                                                    ? t('chat.sessions.unpin')
                                                    : t('chat.sessions.pin')}
                                            >
                                                {session.pinned ? <PinOff size={14} /> : <Pin size={14} />}
                                            </button>
                                            <button
                                                type="button"
                                                className="ui-icon-button"
                                                onClick={() => beginRename(session)}
                                                aria-label={t('chat.sessions.rename')}
                                                title={t('chat.sessions.rename')}
                                            >
                                                <Pencil size={14} />
                                            </button>
                                            <button
                                                type="button"
                                                className="ui-icon-button ui-icon-button--danger"
                                                // Shift skips the dialog, like Shift+Delete in the explorer.
                                                onClick={(event) => {
                                                    if (event.shiftKey) onDelete(session.id);
                                                    else setPendingDelete(session);
                                                }}
                                                aria-label={t('chat.sessions.delete')}
                                                title={t('chat.sessions.deleteHint')}
                                            >
                                                <Trash2 size={14} />
                                            </button>
                                        </span>
                                    </>
                                )}
                            </li>
                        );
                    })}
                </ul>
                )}

                {/* The user's own settings for every conversation, at the foot of the list. */}
                <div className={styles.footer}>
                    <button type="button" className={`ui-plain-button ${styles.settingsButton}`} onClick={() => setInstructionsOpen(true)}>
                        <Settings size={16} aria-hidden="true" />
                        <span>{t('chat.instructions.open')}</span>
                    </button>
                </div>
            </aside>
            {instructionsOpen && <ChatInstructionsDialog onClose={() => setInstructionsOpen(false)} />}
            <ConfirmDialog
                isOpen={pendingDelete !== null}
                onClose={() => setPendingDelete(null)}
                onConfirm={() => {
                    if (pendingDelete) onDelete(pendingDelete.id);
                    setPendingDelete(null);
                }}
                icon={<Trash2 size={24} />}
                title={t('chat.sessions.delete')}
                message={
                    <>
                        <strong>
                            {pendingDelete?.title.trim() || t('chat.sessions.untitled')}
                        </strong>
                        <br />
                        {t('chat.sessions.deleteConfirm')}
                    </>
                }
            />
        </>
    );
};

export default ChatSessionList;
