/**
 * A score the chat kept (a music generation's `.abc` with `output=chat`),
 * open in the host's score viewer over the conversation
 * (yue2-music-backends-2026-10-29.md §6).
 *
 * It is no file of the user's, so the file preview, which reads a file by
 * its id, cannot open it: its bytes are read from the conversation and handed
 * to the viewer, which draws, plays and shows it read-only. A score filed in
 * a folder opens in the file preview instead (`useChatFilePreview`).
 */

import React, { useEffect, useId, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { X } from 'lucide-react';
import { useModalLayer } from '@rag-system/ui-kit/hooks/useModalLayer';
import StatusPane from '@rag-system/ui-kit/components/StatusPane';
import { useChatHost } from './chatHost';
import { isChatAbort, useChatTransport } from './chatTransport';
import type { ChatAttachment } from './chatTypes';
import styles from './ChatScoreDialog.module.css';

interface ChatScoreDialogProps {
    attachment: ChatAttachment;
    onClose: () => void;
}

const ChatScoreDialog: React.FC<ChatScoreDialogProps> = ({ attachment, onClose }) => {
    const { t } = useTranslation();
    const titleId = useId();
    const { ScoreViewer } = useChatHost();
    const transport = useChatTransport();
    const layerRef = useModalLayer('all', { onEscape: onClose });
    const url = attachment.previewUrl;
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
    let body: React.ReactNode;
    if (!url || current?.bytes === null) body = <StatusPane tone="error">{t('preview.abcScore.loadFailed')}</StatusPane>;
    else if (!current) body = loading;
    else {
        body = (
            <React.Suspense fallback={loading}>
                <ScoreViewer filename={attachment.name} bytes={current.bytes} />
            </React.Suspense>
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
