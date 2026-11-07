import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { mediaBlocker, pageMediaFacts, type MediaDevice } from './mediaDevices';

/**
 * Whether the microphone or the camera can be used here, and the text for
 * the disabled button's `title` when not. One answer for the chat's voice
 * input and camera (and whatever asks for them next).
 */
export const useMediaAvailability = (device: MediaDevice) => {
    const { t } = useTranslation();
    return useMemo(() => {
        const blocker = mediaBlocker(pageMediaFacts(), device);
        return {
            available: blocker === null,
            /** `null` when available. */
            reason: blocker === null ? null : t(`media.blocked.${blocker}.${device}`),
        };
    }, [device, t]);
};
