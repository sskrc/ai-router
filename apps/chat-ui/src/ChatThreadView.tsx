import React, { useLayoutEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { Bot } from 'lucide-react';
import OverlayScrollbar from '@rag-system/ui-kit/components/OverlayScrollbar';
import useEventCallback from '@rag-system/ui-kit/hooks/useEventCallback';
import type { Message } from './chatTypes';
import { useStickToBottom } from './useStickToBottom';
import styles from './ChatThreadView.module.css';

/** How close to the top the reader scrolls before the page above is read. */
const NEAR_TOP_PX = 400;

interface ChatThreadViewProps {
    messages: Message[];
    /** The server has messages above the first one shown, and how to read them. */
    older: { has: boolean; load: () => void };
    /** The rows, one per message. */
    children: React.ReactNode;
}

/**
 * The conversation's scrolling list. It follows the bottom while an answer
 * streams in, unless the reader has scrolled up to read; sending a message,
 * joining a running turn or opening another conversation follows it again.
 *
 * A conversation opens on its newest page (chat-history-light-2026-10-23.md):
 * scrolling near the top, or the button there, reads the page above, and the
 * messages on screen stay where they were.
 */
const ChatThreadView: React.FC<ChatThreadViewProps> = ({ messages, older, children }) => {
    const { t } = useTranslation();
    const scrollRef = useRef<HTMLDivElement>(null);
    const follow = useStickToBottom(scrollRef, messages);
    // Where the first message sat in the list when the page above was
    // asked for (only the first ask counts until the page is in). The page
    // goes in above the reader and the rows around the window change height
    // as they are drawn, so the list is put back on that message for a few
    // frames after the page is in.
    const anchorRef = useRef<{ top: number } | null>(null);
    const firstKeyRef = useRef<string | undefined>(undefined);

    const rowTop = (element: HTMLElement, key: string) => {
        const row = [...element.querySelectorAll<HTMLElement>('[data-row-key]')].find((candidate) => candidate.dataset.rowKey === key);
        return row ? row.getBoundingClientRect().top - element.getBoundingClientRect().top : null;
    };
    const loadOlder = useEventCallback(() => {
        const element = scrollRef.current;
        if (!element || !older.has) return;
        const first = messages[0]?.rowKey;
        const top = first ? rowTop(element, first) : null;
        if (anchorRef.current === null && top !== null) anchorRef.current = { top };
        // Reading the page above is not following the bottom.
        follow.release();
        older.load();
    });

    // Only the reader scrolling up asks for the page above: the list jumping
    // to its bottom as a conversation opens passes the top on its way.
    const lastTopRef = useRef(0);
    const onScroll = useEventCallback(() => {
        follow.onScroll();
        const element = scrollRef.current;
        if (!element) return;
        const top = element.scrollTop;
        if (top < lastTopRef.current && top < NEAR_TOP_PX) loadOlder();
        lastTopRef.current = top;
    });

    useLayoutEffect(() => {
        const element = scrollRef.current;
        const first = messages[0]?.rowKey;
        const previous = firstKeyRef.current;
        firstKeyRef.current = first;
        const anchor = anchorRef.current;
        if (!element || previous === undefined || first === previous || !anchor) return undefined;
        anchorRef.current = null;
        if (!messages.some((message) => message.rowKey === previous)) return undefined;
        const settle = () => {
            const now = rowTop(element, previous);
            if (now !== null) element.scrollTop += now - anchor.top;
        };
        settle();
        let frames = 0;
        let frame = 0;
        const again = () => {
            settle();
            frames += 1;
            if (frames < 3) frame = window.requestAnimationFrame(again);
        };
        frame = window.requestAnimationFrame(again);
        return () => window.cancelAnimationFrame(frame);
    }, [messages]);

    return (
        <>
            <div className={`ui-oscroll ${styles.messageList}`} ref={scrollRef} onScroll={onScroll} onKeyDown={follow.onKeyDown} tabIndex={-1}>
                {/* In the list, centred in what is above the composer: laid
                    over the whole panel, a short one put it under the box
                    (chat-ui-feedback-2026-10-29.md U5). */}
                {messages.length === 0 && (
                    <div className={styles.emptyState}>
                        <Bot size={48} strokeWidth={1} />
                        <p className={styles.emptyText}>{t('chat.empty')}</p>
                    </div>
                )}
                {older.has && (
                    <button type="button" className={styles.olderButton} onClick={loadOlder}>
                        {t('chat.olderMessages')}
                    </button>
                )}
                {children}
            </div>
            <OverlayScrollbar targetRef={scrollRef} />
        </>
    );
};

export default ChatThreadView;
