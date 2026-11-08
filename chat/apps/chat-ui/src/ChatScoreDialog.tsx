/**
 * A score a call made or a job of the app's made (a music generation's
 * `.abc`), open in the chat's own score viewer over the conversation
 * (yue2-music-backends-2026-10-29.md §6, chat-product-split-2026-11-07.md G9).
 *
 * Its bytes are read where the transport serves them (the conversation's
 * `attachmentUrl`, or the app's `fileUrl` for a job's file) and handed to the
 * viewer, which draws it and shows its text, read-only. The viewer and its
 * library are loaded when a score is first opened.
 */

import React, { useEffect, useId, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { X } from 'lucide-react';
import { useModalLayer } from '@sskrc/ui-kit/hooks/useModalLayer';
import StatusPane from '@sskrc/ui-kit/components/StatusPane';
import { isChatAbort, useChatTransport } from './chatTransport';
import type { ChatAttachment } from './chatTypes';
import { MAX_SCORE_BYTES } from './scoreLimits';
import styles from './ChatScoreDialog.module.css';

const ScoreViewer = React.lazy(() => import('./ScoreViewer'));

/**
 * The score's view failing (its code could not be loaded, as when the page
 * outlived a release and the file is gone, or drawing threw) is said in the
 * dialog: the chat around it stays.
 */
class ScoreBoundary extends React.Component<{ failed: React.ReactNode; children: React.ReactNode }, { failed: boolean }> {
    state = { failed: false };

    static getDerivedStateFromError(): { failed: boolean } {
        return { failed: true };
    }

    componentDidCatch(error: unknown) {
        console.error('Failed to show the score:', error);
    }

    render(): React.ReactNode {
        return this.state.failed ? this.props.failed : this.props.children;
    }
}

interface ChatScoreDialogProps {
    attachment: ChatAttachment;
    onClose: () => void;
}

const ChatScoreDialog: React.FC<ChatScoreDialogProps> = ({ attachment, onClose }) => {
    const { t } = useTranslation();
    const titleId = useId();
    const transport = useChatTransport();
    const layerRef = useModalLayer('all', { onEscape: onClose });
    // A score whose size says it is past what is read is not fetched (a job's file comes with no size, and is read).
    const tooLarge = attachment.size > MAX_SCORE_BYTES;
    const url = tooLarge ? undefined : attachment.previewUrl;
    // The bytes of the score at `url`, or `null` when they could not be read.
    const [read, setRead] = useState<{ url: string; bytes: Uint8Array | null } | null>(null);
    const current = read?.url === url ? read : null;

    useEffect(() => {
        if (!url) return undefined;
        const controller = new AbortController();
        transport.readUrl(url, controller.signal)
            .then((buffer) => setRead({ url, bytes: new Uint8Array(buffer) }))
            .catch((error: unknown) => {
                if (controller.signal.aborted || isChatAbort(error)) return;
                console.error('Failed to read the score:', error);
                setRead({ url, bytes: null });
            });
        return () => controller.abort();
    }, [url, transport]);

    const loading = <StatusPane tone="loading">{t('preview.abcScore.loading')}</StatusPane>;
    const failed = <StatusPane tone="error">{t('preview.abcScore.loadFailed')}</StatusPane>;
    let body: React.ReactNode;
    if (tooLarge) body = <StatusPane tone="error">{t('chat.score.tooLarge')}</StatusPane>;
    else if (!url || current?.bytes === null) body = failed;
    else if (!current) body = loading;
    else {
        body = (
            <ScoreBoundary key={url} failed={failed}>
                <React.Suspense fallback={loading}>
                    <ScoreViewer name={attachment.name} bytes={current.bytes} />
                </React.Suspense>
            </ScoreBoundary>
        );
    }

    return createPortal(
        <div className={`modal-backdrop modal-backdrop--center ${styles.overlay}`} onClick={onClose}>
            <div
                ref={layerRef}
                role="dialog"
                aria-modal="true"
                aria-labelledby={titleId}
                className={`modal-sheet ${styles.dialog}`}
                onClick={(event) => event.stopPropagation()}
            >
                <div className={styles.header}>
                    <h3 id={titleId} className={`ui-text-ellipsis ${styles.title}`}>{attachment.name}</h3>
                    <button type="button" className="ui-icon-button" onClick={onClose} aria-label={t('common.close')} title={t('common.close')}>
                        <X size={20} />
                    </button>
                </div>
                <div className={styles.body}>{body}</div>
            </div>
        </div>,
        document.body,
    );
};

export default ChatScoreDialog;
