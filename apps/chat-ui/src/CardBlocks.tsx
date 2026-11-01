/**
 * The blocks an approval card is drawn from: its lines of text, the change it
 * would make, the arguments or content it would send. A card's way of drawing
 * (the generic one, or what an app registered for its kind: `ChatHost.cardKinds`)
 * is made of these, so a long preview is folded the same in every card.
 */

import React from 'react';
import { useTranslation } from 'react-i18next';
import GrowiMarkdownPreview from '@rag-system/ui-kit/markdown/GrowiMarkdownPreview';
import { useChatPictures } from './chatImagePolicy';
import { CodeBlock, DiffBlock } from './CodeBlock';
import { collapsedArguments } from './operationFollowUp';
import type { OpenPanels } from './openPanels';
import styles from './CardBlocks.module.css';

/** Lines of a diff a card shows before "show all". */
const DIFF_PREVIEW_LINES = 8;

/** The card's own name for what it would do. */
export const CardTitle: React.FC<{ children: React.ReactNode }> = ({ children }) => (
    <div className={styles.cardTitle}>{children}</div>
);

/** What the operation would do, in a line or two. */
export const CardSummary: React.FC<{ children: React.ReactNode }> = ({ children }) => (
    <div className={styles.operationSummary}>{children}</div>
);

/** What to check before the click. */
export const CardWarning: React.FC<{ children: React.ReactNode }> = ({ children }) => (
    <div className={styles.operationWarning}>{children}</div>
);

/** The file or place the operation acts on, under a label. */
export const CardTarget: React.FC<{ label: string; children: React.ReactNode }> = ({ label, children }) => (
    <div className={styles.operationTarget}>{label}: {children}</div>
);

/**
 * The change a pending edit would make, as a unified diff
 * (chat-agent-upgrade-2026-09-20.md). Folded past a few lines; `panelKey`
 * is where the fold is kept.
 */
export const DiffPreview: React.FC<{
    diff: string;
    panelKey: string;
    panels: OpenPanels;
    added?: number;
    removed?: number;
}> = ({ diff, panelKey, panels, added, removed }) => {
    const { t } = useTranslation();
    const lines = diff.split('\n');
    const expanded = panels.isOpen(panelKey);
    const shown = expanded ? lines : lines.slice(0, DIFF_PREVIEW_LINES);
    return (
        <div className={styles.diffBlock}>
            <div className={styles.diffHeader}>
                <span>{t('chat.operations.diff')}</span>
                {(typeof added === 'number' || typeof removed === 'number') && (
                    <span>{t('chat.operations.lineCounts', { added: added ?? 0, removed: removed ?? 0 })}</span>
                )}
                {lines.length > DIFF_PREVIEW_LINES && (
                    <button
                        type="button"
                        className="ui-quiet-action"
                        onClick={() => panels.toggle(panelKey)}
                        aria-expanded={expanded}
                    >
                        {expanded ? t('chat.operations.hideDiff') : t('chat.operations.showDiff', { count: lines.length })}
                    </button>
                )}
            </div>
            <DiffBlock lines={shown} hidden={expanded ? 0 : Math.max(lines.length - DIFF_PREVIEW_LINES, 0)} />
        </div>
    );
};

/**
 * A text the card shows under a label, folded past a few lines or characters
 * (the whole text is a click away, in a box that wraps): what a call would
 * send (security-review-2026-10-06.md SR-26: the click is made knowing it).
 * `draw` draws the text that is shown, the whole or the cut one.
 */
const FoldedText: React.FC<{
    label: string;
    /** What the toggle says when the whole text is shown. */
    hideLabel: string;
    text: string;
    panelKey: string;
    panels: OpenPanels;
    draw: (shown: string) => React.ReactNode;
}> = ({ label, hideLabel, text, panelKey, panels, draw }) => {
    const { t } = useTranslation();
    const lines = text.split('\n');
    const expanded = panels.isOpen(panelKey);
    const collapsed = collapsedArguments(text);
    return (
        <div className={styles.argumentsBlock}>
            <div className={styles.argumentsHeader}>
                <span>{label}</span>
                {collapsed !== null && (
                    <button
                        type="button"
                        className="ui-quiet-action"
                        onClick={() => panels.toggle(panelKey)}
                        aria-expanded={expanded}
                    >
                        {expanded ? hideLabel : t('chat.operations.showArguments', { count: lines.length })}
                    </button>
                )}
            </div>
            {draw(expanded || collapsed === null ? text : collapsed)}
        </div>
    );
};

/** What a call would send: the arguments, as the server or the app wrote them for the card. */
export const ArgumentsPreview: React.FC<{ text: string; panelKey: string; panels: OpenPanels }> = ({ text, panelKey, panels }) => {
    const { t } = useTranslation();
    return (
        <FoldedText
            label={t('chat.operations.arguments')}
            hideLabel={t('chat.operations.hideArguments')}
            text={text}
            panelKey={panelKey}
            panels={panels}
            draw={(shown) => <CodeBlock kind="output">{shown}</CodeBlock>}
        />
    );
};

/** A preview that is plain text. */
export const TextPreview: React.FC<{ text: string; panelKey: string; panels: OpenPanels }> = ({ text, panelKey, panels }) => {
    const { t } = useTranslation();
    return (
        <FoldedText
            label={t('chat.operations.content')}
            hideLabel={t('chat.operations.hideContent')}
            text={text}
            panelKey={panelKey}
            panels={panels}
            draw={(shown) => <CodeBlock kind="output">{shown}</CodeBlock>}
        />
    );
};

/**
 * A preview that is Markdown, drawn as the answer's text is: an image comes
 * only from where the chat may load one (`useChatPictures`), whatever the
 * app wrote.
 */
export const MarkdownPreview: React.FC<{ text: string; panelKey: string; panels: OpenPanels }> = ({ text, panelKey, panels }) => {
    const { t } = useTranslation();
    const pictures = useChatPictures();
    return (
        <FoldedText
            label={t('chat.operations.content')}
            hideLabel={t('chat.operations.hideContent')}
            text={text}
            panelKey={panelKey}
            panels={panels}
            draw={(shown) => (
                <div className={styles.markdownBody}>
                    <GrowiMarkdownPreview content={shown} normalizeMathDelimiters allowImageSrc={pictures.mayLoad} />
                </div>
            )}
        />
    );
};
