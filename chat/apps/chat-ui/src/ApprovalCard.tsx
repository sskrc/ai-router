/**
 * The card of an operation that waits for the user's click, or runs after it
 * (ai-router-2026-11-01.md F4). The header and the buttons are the chat's and
 * the same for every card; between them is the card's body: what the app
 * registered for the card's kind (`ChatHost.cardKinds`), or, for a kind it
 * did not, the generic body drawn from the card's `title`, `summary` and
 * `preview`. Settled, an operation is its call's line (ToolTraceView.tsx).
 */

import React from 'react';
import { useTranslation } from 'react-i18next';
import { AlertTriangle, Check, Loader2, ShieldCheck, X } from 'lucide-react';
import { useChatHost, type ChatCardBodyProps } from './chatHost';
import { ArgumentsPreview, CardSummary, CardTitle, DiffPreview, MarkdownPreview, TextPreview } from './CardBlocks';
import { cardKindOf, cardOf, diffLineCounts, maskedJson } from './cardPreview';
import { alwaysAllowKey } from './operationFollowUp';
import type { OpenPanels } from './openPanels';
import type { ToolTraceItem } from './chatTypes';
import styles from './ApprovalCard.module.css';

/** An approval card's operation, as the server sent it. */
type PendingOperation = NonNullable<ToolTraceItem['pending_operation']>;

/**
 * The body of a card whose kind nobody registered: the app's own words for
 * it (`title`, `summary`) and its `preview` as its format says. A JSON
 * preview hides the values of secret-looking keys, as an MCP call's card does.
 */
const GenericCardBody: React.FC<ChatCardBodyProps> = ({ card, trace, panelKey, panels }) => {
    const { t } = useTranslation();
    const summary = card.summary || trace.operation_summary;
    const preview = card.preview;
    return (
        <>
            {card.title && <CardTitle>{card.title}</CardTitle>}
            {summary && <CardSummary>{summary}</CardSummary>}
            {preview?.format === 'diff' && (
                <DiffPreview diff={preview.body} panelKey={panelKey} panels={panels} {...diffLineCounts(preview.body)} />
            )}
            {preview?.format === 'markdown' && <MarkdownPreview text={preview.body} panelKey={panelKey} panels={panels} />}
            {preview?.format === 'text' && <TextPreview text={preview.body} panelKey={panelKey} panels={panels} />}
            {preview?.format === 'json' && (
                <ArgumentsPreview
                    text={maskedJson(preview.body, (count) => t('chat.operations.hiddenValue', { count }))}
                    panelKey={panelKey}
                    panels={panels}
                />
            )}
        </>
    );
};

interface ApprovalCardViewProps {
    trace: ToolTraceItem;
    /** Where this call is in its message and who made it: the card's folds are kept under it. */
    panelKey: string;
    panels: OpenPanels;
    /** `executing` while the click runs. */
    busy: boolean;
    /** A sub-agent's card: it is answered in its parent's card. */
    nested: boolean;
    onExecute: (operation: PendingOperation) => Promise<void>;
    onReject: (operation: PendingOperation) => void;
    /** "Always allow": what the card is remembered by runs without a click for the rest of the page session. */
    onAllowKindAlways: (key: string) => void;
}

const ApprovalCardView: React.FC<ApprovalCardViewProps> = ({
    trace,
    panelKey,
    panels,
    busy,
    nested,
    onExecute,
    onReject,
    onAllowKindAlways,
}) => {
    const { t } = useTranslation();
    const { cardKinds } = useChatHost();
    const operation = trace.pending_operation;
    const kind = cardKindOf(operation);
    const Body = (kind !== undefined && Object.hasOwn(cardKinds, kind) ? cardKinds[kind] : undefined) ?? GenericCardBody;
    const allowKey = alwaysAllowKey(operation);

    return (
        <div className={styles.operationCard}>
            <div className={styles.operationHeader}>
                {busy ? <Loader2 size={13} className="animate-spin" /> : <AlertTriangle size={13} />}
                <span>{busy ? t('chat.operations.executing') : t('chat.operations.pending')}</span>
            </div>
            <Body operation={operation ?? {}} card={cardOf(operation, trace.operation_summary)} trace={trace} panelKey={panelKey} panels={panels} />
            {operation && !busy && nested && (
                <div className={styles.nestedPendingNote}>{t('chat.operations.nestedPending')}</div>
            )}
            {operation && !busy && !nested && (
                <div className={styles.operationActions}>
                    <button
                        type="button"
                        onClick={() => void onExecute(operation)}
                        className={styles.executeButton}
                    >
                        <Check size={13} />
                        {t('chat.operations.execute')}
                    </button>
                    {allowKey && (
                        <button
                            type="button"
                            onClick={() => {
                                onAllowKindAlways(allowKey);
                                void onExecute(operation);
                            }}
                            title={operation.kind === 'mcp_call'
                                ? t('chat.operations.alwaysAllowToolHint', { tool: operation.target?.path || '' })
                                : t('chat.operations.alwaysAllowHint')}
                            className={styles.alwaysAllowButton}
                        >
                            <ShieldCheck size={13} />
                            {t('chat.operations.alwaysAllow')}
                        </button>
                    )}
                    <button
                        type="button"
                        onClick={() => onReject(operation)}
                        className={styles.rejectButton}
                    >
                        <X size={13} />
                        {t('chat.operations.reject')}
                    </button>
                </div>
            )}
        </div>
    );
};

export default ApprovalCardView;
