/**
 * A message's thinking, one line until opened: a line of the trace, in the
 * same quiet type as the tool calls (chat-tool-trace-quiet-2026-10-28.md).
 *
 * Out of `ToolTraceView.tsx` when the thinking stopped coming back with the
 * conversation (chat-history-light-2026-10-23.md): a stored message carries
 * the last line and the length, and the text is fetched when the card is
 * opened. A turn streaming here holds its thinking on the trace and draws
 * only the last lines of it, however long it grows.
 *
 * Folded, the card is one row high and shows the newest row the model has
 * finished writing (chat-answer-unboxed-thinking-ticker-2026-10-29.md).
 */

import React, { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Brain, Loader2 } from 'lucide-react';
import type { Message } from './chatTypes';
import { thinkingTail, tickerLines, THINKING_TAIL_LINES } from './thinkingText';
import styles from './ThinkingPanel.module.css';

/** How long the window takes to slide up to a new row: `--duration-base`, `--ease-standard`. */
const SLIDE_MS = 200;
const SLIDE_EASING = 'cubic-bezier(0.4, 0, 0.2, 1)';

/** The tops of the rows an element's text wraps into, top to bottom. */
const rowTops = (element: HTMLElement): number[] => {
    const range = document.createRange();
    range.selectNodeContents(element);
    const tops: number[] = [];
    for (const rect of Array.from(range.getClientRects())) {
        // A row set in two fonts comes back in pieces at about the same top.
        if (rect.height > 0 && !tops.some((top) => Math.abs(top - rect.top) < rect.height / 2)) tops.push(rect.top);
    }
    return tops.sort((a, b) => a - b);
};

/** The row the window last showed, and the first line it was measured on. */
interface Placement {
    row?: string;
    first?: string;
}

/**
 * Moves the window's reel to the newest finished row: the last row, or the
 * one above it while the last is being written. A new row slides in from
 * below (`slide`); a row is known by its line's start and its place in the
 * line, which do not change as lines come into and leave the reel.
 */
const placeReel = (frame: HTMLElement, placed: Placement, slide: boolean) => {
    const reel = frame.firstElementChild;
    if (!(reel instanceof HTMLElement)) return;
    const origin = reel.getBoundingClientRect().top;
    const lines = Array.from(reel.children) as HTMLElement[];
    const rows = lines.flatMap((line) => rowTops(line).map((top, row) => ({ key: `${line.dataset.start}:${row}`, top: top - origin })));
    const at = Math.max(0, rows.length - (reel.dataset.open ? 2 : 1));
    const target = rows[at];
    if (!target) return;
    const first = lines[0]?.dataset.start;
    const moved = target.key !== placed.row;
    // A slide still running was set on the old row, or on lines that have left.
    if (moved || first !== placed.first) reel.getAnimations().forEach((animation) => animation.cancel());
    reel.style.transform = `translateY(${-target.top}px)`;
    if (slide && moved && placed.row !== undefined && !window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
        const from = at > 0 ? rows[at - 1].top : target.top - frame.clientHeight;
        reel.animate(
            [{ transform: `translateY(${-from}px)` }, { transform: `translateY(${-target.top}px)` }],
            { duration: SLIDE_MS, easing: SLIDE_EASING },
        );
    }
    placed.row = target.key;
    placed.first = first;
};

/**
 * The folded card's line: a window one row high on the thinking's last two
 * lines, as they wrap in the card's width. It shows the newest row written
 * to its end; the row being written waits under it, and the window slides
 * up a row when the text moves past one. The very first row is shown as it
 * is written, there being nothing finished before it. A thinking that is
 * over shows its last row.
 */
const ThinkingTicker: React.FC<{ text: string; live: boolean }> = ({ text, live }) => {
    const { lines, open } = tickerLines(text, live);
    const frameRef = useRef<HTMLSpanElement>(null);
    const placed = useRef<Placement>({});
    useLayoutEffect(() => {
        if (frameRef.current) placeReel(frameRef.current, placed.current, true);
    }, [text, live]);
    // Another width wraps the lines into other rows.
    useEffect(() => {
        const frame = frameRef.current;
        if (!frame || typeof ResizeObserver === 'undefined') return undefined;
        const observer = new ResizeObserver(() => placeReel(frame, placed.current, false));
        observer.observe(frame);
        return () => observer.disconnect();
    }, []);
    return (
        <span ref={frameRef} className={styles.ticker}>
            <span className={styles.reel} data-open={open || undefined}>
                {lines.map((line) => (
                    <span key={line.start} data-start={line.start} className={styles.tickerLine}>{line.text}</span>
                ))}
            </span>
        </span>
    );
};

interface CardProps {
    /** The thinking the folded card's window is drawn from. */
    folded: string;
    /** The thinking is still being written. */
    live: boolean;
    expanded: boolean;
    onToggle: () => void;
    children: React.ReactNode;
}

const ThinkingCard: React.FC<CardProps> = ({ folded, live, expanded, onToggle, children }) => {
    const { t } = useTranslation();
    return (
        <div
            className={styles.card}
            role="button"
            tabIndex={0}
            aria-expanded={expanded}
            aria-label={t('chat.thinking.label')}
            onClick={onToggle}
            onKeyDown={(event) => {
                if (event.key === 'Enter' || event.key === ' ') {
                    event.preventDefault();
                    onToggle();
                }
            }}
        >
            <span className={styles.head}>
                <Brain size={14} className={styles.icon} />
                <span className={styles.label}>{t('chat.thinking.label')}</span>
                {!expanded && <ThinkingTicker text={folded} live={live} />}
            </span>
            {expanded && <span className={styles.text}>{children}</span>}
        </div>
    );
};

/**
 * A thinking card of the trace, the text all here (a turn streamed into
 * this screen); `live` while the model is still writing it. Opened, it
 * draws the last THINKING_TAIL_LINES lines; the rest only when asked for.
 */
export const StreamedThinking: React.FC<{ text: string; live: boolean; expanded: boolean; onToggle: () => void }> = ({ text, live, expanded, onToggle }) => {
    const { t } = useTranslation();
    const [whole, setWhole] = useState(false);
    if (!text.trim()) return null;
    const tail = thinkingTail(text, THINKING_TAIL_LINES);
    const shown = whole ? text.trimEnd() : tail.text;
    return (
        <div className={styles.block}>
            <ThinkingCard folded={text} live={live} expanded={expanded} onToggle={onToggle}>
                {shown}
            </ThinkingCard>
            {expanded && tail.hidden > 0 && (
                <button type="button" className={styles.more} onClick={() => setWhole((value) => !value)}>
                    {whole ? t('chat.thinkingPanel.showTail', { count: THINKING_TAIL_LINES }) : t('chat.thinkingPanel.showAll', { count: tail.hidden })}
                </button>
            )}
        </div>
    );
};

/**
 * The thinking of a stored message: the last row of its last line until
 * opened, then the text the server kept (its first 32,000 characters),
 * fetched on the first opening. What the server did not keep is counted,
 * not shown.
 */
export const StoredThinking: React.FC<{ message: Message; onLoad: () => Promise<void> }> = ({ message, onLoad }) => {
    const { t } = useTranslation();
    const [expanded, setExpanded] = useState(false);
    const [state, setState] = useState<'idle' | 'loading' | 'failed'>('idle');
    const text = message.thinking;
    const folded = message.thinkingTail || text || '';
    if (!folded.trim()) return null;
    const toggle = () => {
        const opening = !expanded;
        setExpanded(opening);
        if (opening && text === undefined && state !== 'loading') {
            setState('loading');
            onLoad().then(() => setState('idle'), () => setState('failed'));
        }
    };
    const left = text !== undefined && message.thinkingChars !== undefined
        ? message.thinkingChars - Array.from(text).length
        : 0;
    return (
        <div className={styles.block}>
            <ThinkingCard folded={folded} live={false} expanded={expanded} onToggle={toggle}>
                {text !== undefined
                    ? text.trimEnd()
                    : state === 'failed'
                        ? t('chat.thinkingPanel.loadFailed')
                        : <Loader2 size={14} className="animate-spin" aria-label={t('chat.thinkingPanel.loading')} />}
            </ThinkingCard>
            {expanded && left > 0 && (
                <div className={styles.omitted}>{t('chat.thinkingPanel.omitted', { count: left })}</div>
            )}
        </div>
    );
};
