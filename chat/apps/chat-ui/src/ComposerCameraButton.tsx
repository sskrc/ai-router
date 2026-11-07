import React, { Suspense, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Camera } from 'lucide-react';
import { useMediaAvailability } from './useMediaAvailability';

const CameraCaptureDialog = React.lazy(() => import('./CameraCaptureDialog'));

interface ComposerCameraButtonProps {
    /** The picture taken, as a file: attached like one chosen. */
    onPicture: (file: File) => void;
    /** Why nothing came of it, for the composer's notice. */
    onNotice: (message: string) => void;
}

/**
 * The camera in the composer (chat-media-input-2026-10-24.md, H1): opens the
 * preview, and the picture taken joins the attachments, shrunk to what the
 * model is sent. Off, with the reason as its `title`, over plain HTTP or in
 * a browser without a camera API. The dialog is loaded when first opened.
 */
const ComposerCameraButton: React.FC<ComposerCameraButtonProps> = ({ onPicture, onNotice }) => {
    const { t } = useTranslation();
    const media = useMediaAvailability('camera');
    const [open, setOpen] = useState(false);
    const label = t('chat.camera.open');
    return (
        <>
            <button
                type="button"
                className="chat-composer-icon"
                onClick={() => setOpen(true)}
                disabled={!media.available}
                aria-label={label}
                title={media.reason ?? label}
            >
                <Camera size={20} />
            </button>
            {open && (
                <Suspense fallback={null}>
                    <CameraCaptureDialog
                        onClose={() => setOpen(false)}
                        onCapture={onPicture}
                        onFailure={(reason) => onNotice(t(`chat.camera.failures.${reason}`))}
                    />
                </Suspense>
            )}
        </>
    );
};

export default ComposerCameraButton;
