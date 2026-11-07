/**
 * What a shared camera frame left in a message: the marker ("camera image,
 * not saved") and, folded under it, the words the frame showed, which the
 * model keeps reading in later turns. The user can delete them; the server
 * then drops them from the stored conversation and from what is sent
 * (chat-camera-text-2026-10-30.md).
 */

import React, { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Camera, Trash2 } from 'lucide-react';
import { chatErrorMessage } from './chatTransport';
import type { ChatAttachment } from './chatTypes';
import styles from './CameraWordsCard.module.css';

interface CameraWordsCardProps {
    attachment: ChatAttachment;
    /** Deletes the words; without it (a turn is being read) they are shown without the button. */
    onDelete?: (attachmentId: string) => Promise<void>;
}

const CameraWordsCard: React.FC<CameraWordsCardProps> = ({ attachment, onDelete }) => {
    const { t } = useTranslation();
    const [deleting, setDeleting] = useState(false);
    const [failure, setFailure] = useState('');
    const words = attachment.content;
    const remove = async () => {
        if (!onDelete) return;
        setDeleting(true);
        setFailure('');
        try {
            await onDelete(attachment.id);
        } catch (error) {
            setFailure(chatErrorMessage(error, t('chat.camera.wordsDeleteFailed')));
        } finally {
            setDeleting(false);
        }
    };
    const label = t('chat.camera.wordsDelete');
    return (
        <div className={styles.card}>
            <Camera size={14} className={styles.icon} />
            <div className={styles.text}>
                <div className={styles.name}>{t('chat.camera.unsaved')}</div>
                {words && (
                    <details>
                        <summary className={`${styles.meta} ${styles.summary}`}>{t('chat.camera.words')}</summary>
                        <div className={styles.wordsText}>{words}</div>
                    </details>
                )}
                {failure && <div className={styles.meta} role="status">{failure}</div>}
            </div>
            {words && onDelete && (
                <button type="button" className="ui-icon-button" aria-label={label} title={label} disabled={deleting} onClick={() => void remove()}>
                    <Trash2 size={15} />
                </button>
            )}
        </div>
    );
};

export default CameraWordsCard;
