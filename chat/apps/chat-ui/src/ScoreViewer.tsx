/**
 * A score in ABC notation, drawn by the chat (chat-product-split-2026-11-07.md
 * G9): a music generation's `.abc` (YuE2's dialect: two voices and the chord
 * symbols, yue2-music-backends-2026-10-29.md §6) is the output of a tool of
 * the chat's own, so every app that holds the chat shows it the same way. Two
 * views: the score drawn (`scoreDrawing.ts`), and its text. A score that is
 * not drawn (past the limits of `scoreLimits.ts`, or nothing abcjs reads as a
 * tune) is its text, and says why.
 */

import React, { useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AlertCircle } from 'lucide-react';
import { drawScore, scoreTextOf, type Undrawn } from './scoreDrawing';
import { MAX_SCORE_CHARS, MAX_SCORE_OPENINGS } from './scoreLimits';
import styles from './ScoreViewer.module.css';

export interface ScoreViewerProps {
    name: string;
    bytes: Uint8Array;
}

type View = 'score' | 'text';

const ScoreViewer: React.FC<ScoreViewerProps> = ({ name, bytes }) => {
    const { t } = useTranslation();
    const shown = useMemo(() => scoreTextOf(bytes), [bytes]);
    const toDraw = 'draw' in shown ? shown.draw : null;
    // Drawn apart from the page as the score is shown (the one reading of it), and put in the box below once it is there.
    const drawn = useMemo(() => (toDraw === null ? null : drawScore(toDraw)), [toDraw]);
    const [view, setView] = useState<View>('score');
    const target = useRef<HTMLDivElement>(null);

    useLayoutEffect(() => {
        const box = target.current;
        if (!box || !drawn?.tune) return undefined;
        box.replaceChildren(drawn.paper);
        return () => box.replaceChildren();
    }, [drawn]);

    if ('refused' in shown) {
        return (
            <div className={styles.viewer}>
                <div className={styles.notice} role="status">
                    <AlertCircle size={14} />
                    <span>{shown.refused === 'tooLarge' ? t('chat.score.tooLarge') : t('chat.score.unreadable')}</span>
                </div>
            </div>
        );
    }

    const undrawn: Undrawn | 'noTune' | null = 'undrawn' in shown ? shown.undrawn : drawn && !drawn.tune ? 'noTune' : null;
    let notice: string | null = null;
    if (undrawn === 'tooLong') notice = t('chat.score.tooLong', { max: MAX_SCORE_CHARS.toLocaleString() });
    else if (undrawn === 'tooIntricate') notice = t('chat.score.tooIntricate', { max: MAX_SCORE_OPENINGS.toLocaleString() });
    else if (undrawn) notice = t('chat.score.notDrawn');
    // Nothing drawn to look at: the text is what there is.
    const current: View = notice ? 'text' : view;
    return (
        <div className={styles.viewer}>
            <div className={styles.views} role="group" aria-label={t('chat.score.views', { name })}>
                {(['score', 'text'] as const).map((one) => (
                    <button
                        key={one}
                        type="button"
                        className={`${styles.viewButton} ${current === one ? styles.viewButtonOn : ''}`}
                        aria-pressed={current === one}
                        disabled={one === 'score' && notice !== null}
                        onClick={() => setView(one)}
                    >
                        {one === 'score' ? t('chat.attachments.score') : t('chat.score.text')}
                    </button>
                ))}
            </div>
            {notice && (
                <div className={styles.notice} role="status">
                    <AlertCircle size={14} />
                    <span>{notice}</span>
                </div>
            )}
            {/* The drawn score stays while the text is shown, so going back does not draw it again. */}
            <div ref={target} className={`${styles.drawn} ${current === 'score' ? '' : styles.hidden}`} />
            {current === 'text' && <pre className={styles.text}>{shown.text}</pre>}
        </div>
    );
};

export default ScoreViewer;
