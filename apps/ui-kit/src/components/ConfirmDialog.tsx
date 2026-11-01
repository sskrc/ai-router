import React, { useId, useState } from 'react';
import { createPortal } from 'react-dom';
import { motion, AnimatePresence } from 'framer-motion';
import { useTranslation } from 'react-i18next';
import { useModalLayer } from '../hooks/useModalLayer';
import styles from './ConfirmDialog.module.css';

/**
 * The stop-and-ask dialog: a round badge, a question, and two buttons.
 *
 * Three copies of this existed -- `DeleteConfirmModal`, `ShareDeleteConfirmModal`
 * and `PublishDeleteConfirmModal`, 95 to 98 lines each and differing by ten
 * lines, all of them the wording and the name of the prop holding the thing
 * being deleted. Everything else (the portal, the two motion elements and
 * their transforms, the 48px badge, the centred column, the footer pair) was
 * character-for-character the same.
 *
 * Deliberately NOT covered, and why:
 *
 *   `CloseConfirmModal` asks three questions (save / discard / cancel) behind
 *   an accent badge, and `ConflictModal` puts its badge beside the title
 *   instead of above it and renders no portal at all. Both differ from this
 *   shape on six or seven axes at once, with one caller each. Folding them in
 *   would mean seven props used once, which relocates the variation rather
 *   than removing it.
 *
 *   `AlbumsView` asks with `window.confirm`. Moving it here is a behaviour
 *   change (the native dialog is synchronous), not a style one.
 *
 * The tone is fixed to danger because all three callers are destructive. A
 * second tone belongs here when something needs it, not before -- the badge
 * and the confirm button would take it together.
 */
export interface ConfirmDialogProps {
    isOpen: boolean;
    onClose: () => void;
    /**
     * Return the Promise when the action is asynchronous: both buttons stay
     * disabled until it settles, so a second click cannot send the request
     * again (PA-147).
     */
    onConfirm: () => void | Promise<unknown>;
    /** Drawn inside the round badge above the title. */
    icon: React.ReactNode;
    title: React.ReactNode;
    /** The body. A fragment, so a caller can add its own second line. */
    message: React.ReactNode;
    /** Defaults to "Delete", which is what all three callers mean. */
    confirmLabel?: React.ReactNode;
    cancelLabel?: React.ReactNode;
    /** CSS width of the card. */
    width?: string;
}

const ConfirmDialog: React.FC<ConfirmDialogProps> = ({
    isOpen,
    onClose,
    onConfirm,
    icon,
    title,
    message,
    confirmLabel,
    cancelLabel,
    width = '400px',
}) => {
    const { t } = useTranslation();
    const titleId = useId();
    const messageId = useId();
    const [busy, setBusy] = useState(false);
    const modalLayerRef = useModalLayer<HTMLDivElement>('all', { onEscape: () => { if (!busy) onClose(); } });
    // Each opening starts idle, even if the previous confirm is still settling.
    const [wasOpen, setWasOpen] = useState(isOpen);
    if (wasOpen !== isOpen) {
        setWasOpen(isOpen);
        if (isOpen) setBusy(false);
    }

    if (!isOpen) return null;

    const handleConfirm = () => {
        if (busy) return;
        const result = onConfirm();
        if (!(result instanceof Promise)) return;
        setBusy(true);
        void result.catch(() => undefined).finally(() => setBusy(false));
    };

    return createPortal(
        <AnimatePresence>
            {isOpen && (
                <>
                    <motion.div
                        className="modal-backdrop modal-backdrop--center"
                        initial={{ opacity: 0 }}
                        animate={{ opacity: 1 }}
                        exit={{ opacity: 0 }}
                        onClick={busy ? undefined : onClose}
                    />
                    <motion.div
                        ref={modalLayerRef}
                        role="alertdialog"
                        aria-modal="true"
                        aria-labelledby={titleId}
                        aria-describedby={messageId}
                        className="modal-content modal-content--fixed"
                        initial={{ opacity: 0, scale: 0.95, x: '-50%', y: '-40%' }}
                        animate={{ opacity: 1, scale: 1, x: '-50%', y: '-50%' }}
                        exit={{ opacity: 0, scale: 0.95, x: '-50%', y: '-40%' }}
                        style={{ width }}
                    >
                        <div className={styles.body}>
                            <div className="confirm-dialog-badge">{icon}</div>

                            <div>
                                <h3 id={titleId} className={styles.title}>
                                    {title}
                                </h3>
                                <p id={messageId} className={styles.message}>
                                    {message}
                                </p>
                            </div>

                            <div className={styles.actions}>
                                <button
                                    type="button"
                                    onClick={onClose}
                                    disabled={busy}
                                    className={`ui-secondary-action ${styles.cancelButton}`}
                                >
                                    {cancelLabel ?? t('common.cancel')}
                                </button>
                                <button
                                    type="button"
                                    onClick={handleConfirm}
                                    disabled={busy}
                                    aria-busy={busy}
                                    className={`ui-danger-solid ${styles.confirmButton}`}
                                >
                                    {confirmLabel ?? t('common.delete')}
                                </button>
                            </div>
                        </div>
                    </motion.div>
                </>
            )}
        </AnimatePresence>,
        document.body,
    );
};

export default ConfirmDialog;
