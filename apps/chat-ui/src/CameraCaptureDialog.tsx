import React, { useEffect, useId, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { Camera, RefreshCw, X } from 'lucide-react';
import { useModalLayer } from '@rag-system/ui-kit/hooks/useModalLayer';
import { captureFrame } from './cameraCapture';
import styles from './CameraCaptureDialog.module.css';

interface CameraCaptureDialogProps {
    onClose: () => void;
    /** The picture taken, as a file (the dialog closes after). */
    onCapture: (file: File) => void;
    /** Why the camera could not be opened (denied, none there), for the notice. */
    onFailure: (reason: 'denied' | 'failed') => void;
}

type Facing = 'environment' | 'user';

/**
 * The camera's preview and its shutter (chat-media-input-2026-10-24.md, H1).
 * The stream is opened while the dialog is up and stopped the moment it goes
 * (or the camera is switched), so the camera light is on only while it is
 * shown; the picture is a file in memory, sent as an attachment, kept nowhere
 * else. The back camera first on a phone; the button turns to the front one.
 */
const CameraCaptureDialog: React.FC<CameraCaptureDialogProps> = ({ onClose, onCapture, onFailure }) => {
    const { t } = useTranslation();
    const titleId = useId();
    const layerRef = useModalLayer('all', { onEscape: onClose });
    const videoRef = useRef<HTMLVideoElement>(null);
    const [facing, setFacing] = useState<Facing>('environment');
    const [ready, setReady] = useState(false);
    const [taking, setTaking] = useState(false);
    // The handlers of the latest render, without restarting the stream for them.
    const failureRef = useRef(onFailure);
    const closeRef = useRef(onClose);
    useEffect(() => {
        failureRef.current = onFailure;
        closeRef.current = onClose;
    }, [onFailure, onClose]);

    useEffect(() => {
        let cancelled = false;
        let stream: MediaStream | null = null;
        // The element the stream plays in, kept for the cleanup.
        const element = videoRef.current;
        setReady(false);
        navigator.mediaDevices
            .getUserMedia({ video: { facingMode: { ideal: facing }, width: { ideal: 1920 } }, audio: false })
            .then((opened) => {
                if (cancelled) {
                    opened.getTracks().forEach((track) => track.stop());
                    return;
                }
                stream = opened;
                if (!element) return;
                element.srcObject = opened;
                void element.play().then(() => {
                    if (!cancelled) setReady(true);
                }).catch(() => failureRef.current('failed'));
            })
            .catch((error: unknown) => {
                if (cancelled) return;
                failureRef.current(error instanceof DOMException && error.name === 'NotAllowedError' ? 'denied' : 'failed');
                closeRef.current();
            });
        return () => {
            cancelled = true;
            stream?.getTracks().forEach((track) => track.stop());
            if (element) element.srcObject = null;
        };
    }, [facing]);

    const take = async () => {
        const video = videoRef.current;
        if (!video || !ready || taking) return;
        setTaking(true);
        try {
            const file = await captureFrame(video);
            if (file) {
                onCapture(file);
                onClose();
            } else {
                failureRef.current('failed');
            }
        } finally {
            setTaking(false);
        }
    };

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
                    <h3 id={titleId} className={styles.title}>{t('chat.camera.title')}</h3>
                    <button type="button" className="ui-icon-button" onClick={onClose} aria-label={t('common.close')} title={t('common.close')}>
                        <X size={20} />
                    </button>
                </div>
                <div className={styles.stage}>
                    <video ref={videoRef} className={styles.video} playsInline muted aria-label={t('chat.camera.preview')} />
                    {!ready && <p className={styles.waiting} role="status">{t('chat.camera.opening')}</p>}
                </div>
                <div className={styles.footer}>
                    <button
                        type="button"
                        className="ui-icon-button ui-icon-button--bordered"
                        onClick={() => setFacing((current) => (current === 'environment' ? 'user' : 'environment'))}
                        aria-label={t('chat.camera.switch')}
                        title={t('chat.camera.switch')}
                    >
                        <RefreshCw size={18} />
                    </button>
                    <button
                        type="button"
                        className={`ui-primary-action ${styles.shutter}`}
                        onClick={() => void take()}
                        disabled={!ready || taking}
                        aria-label={t('chat.camera.shoot')}
                        title={t('chat.camera.shoot')}
                    >
                        <Camera size={18} /> {t('chat.camera.shoot')}
                    </button>
                </div>
            </div>
        </div>,
        document.body,
    );
};

export default CameraCaptureDialog;
