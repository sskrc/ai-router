/**
 * The composer's attachment chips, and the notice about files it turned
 * away.
 *
 * Split out of `AIChat.tsx` (4,092 lines) as rendering only. The list, the
 * notice and the uploads behind the chips stay in `ChatInterface`.
 */

import React from 'react';
import { useTranslation } from 'react-i18next';
import { AlertTriangle, FileText, Film, Music, X } from 'lucide-react';
import type { ChatAttachment } from './chatTypes';
import { formatBytes, formatDuration } from './chatAttachments';
import styles from './ComposerAttachments.module.css';

interface ComposerAttachmentsProps {
    attachments: ChatAttachment[];
    attachmentNotice: string | null;
    onRemove: (id: string) => void;
}

const ComposerAttachments: React.FC<ComposerAttachmentsProps> = ({ attachments, attachmentNotice, onRemove }) => {
    const { t } = useTranslation();

    /** The second line of a recording's chip: where its upload and transcription stand. */
    const mediaChipStatus = (attachment: ChatAttachment) => {
        const kind = attachment.kind === 'video' ? t('chat.attachments.video') : t('chat.attachments.audio');
        if (attachment.uploadState === 'uploading') {
            return t('chat.attachments.uploading', { percent: Math.round((attachment.uploadProgress ?? 0) * 100) });
        }
        const length = typeof attachment.duration === 'number' ? ` · ${formatDuration(attachment.duration)}` : '';
        const transcript = attachment.transcriptState === 'ready'
            ? t('chat.attachments.transcribed')
            : attachment.transcriptState === 'failed'
                ? t('chat.attachments.transcribeFailed')
                : attachment.transcriptState === 'running'
                    // The server's line already says what it is doing
                    // ("文字起こし中 (経過 30 秒)", "GPU を空けています").
                    ? attachment.transcriptDetail || t('chat.attachments.transcribing')
                    : '';
        return `${kind}${length}${transcript ? ` · ${transcript}` : ''}`;
    };

    if (attachments.length === 0 && !attachmentNotice) return null;
    return (
        <div className={styles.tray}>
            {attachmentNotice && (
                <div
                    role="status"
                    className={styles.rejectedNotice}
                >
                    <AlertTriangle size={14} />
                    <span>{attachmentNotice}</span>
                </div>
            )}
            {attachments.length > 0 && (
                <div className={styles.chipList}>
                    {attachments.map((attachment) => (
                        <div
                            key={attachment.id}
                            className={`${styles.chip} ${(attachment.kind === 'image') ? styles.chipImage : styles.chipNonImage}`}
                        >
                            {attachment.kind === 'image' ? (
                                <img
                                    src={attachment.previewUrl || attachment.dataUrl}
                                    alt={attachment.name}
                                    className={styles.chipThumbnail}
                                />
                            ) : attachment.kind === 'video' ? (
                                <Film size={16} className={styles.chipIcon} />
                            ) : attachment.kind === 'audio' ? (
                                <Music size={16} className={styles.chipIcon} />
                            ) : (
                                <FileText size={16} className={styles.chipIcon} />
                            )}
                            <div className={styles.chipText}>
                                <div className={`ui-text-ellipsis ${styles.chipName}`}>
                                    {attachment.name}
                                </div>
                                <div className={`ui-text-ellipsis ${styles.chipMeta}`}>
                                    {attachment.kind === 'audio' || attachment.kind === 'video'
                                        ? mediaChipStatus(attachment)
                                        : `${attachment.kind === 'image'
                                            ? t('chat.attachments.image')
                                            : attachment.kind === 'document'
                                                ? t('chat.attachments.document')
                                                : t('chat.attachments.text')} · ${formatBytes(attachment.size)}`}
                                </div>
                                {attachment.uploadState === 'uploading' && (
                                    <div className={`ai-tool-progress-track ${styles.uploadTrack}`}>
                                        <div
                                            className={styles.uploadBar}
                                            style={{ width: `${Math.round((attachment.uploadProgress ?? 0) * 100)}%` }}
                                        />
                                    </div>
                                )}
                            </div>
                            <button
                                type="button"
                                onPointerDown={(event) => {
                                    event.stopPropagation();
                                }}
                                onClick={(event) => {
                                    event.preventDefault();
                                    event.stopPropagation();
                                    onRemove(attachment.id);
                                }}
                                aria-label={t('chat.attachments.remove')}
                                title={t('chat.attachments.remove')}
                                className={styles.removeButton}
                            >
                                <X size={14} />
                            </button>
                        </div>
                    ))}
                </div>
            )}
        </div>
    );
};

export default ComposerAttachments;
