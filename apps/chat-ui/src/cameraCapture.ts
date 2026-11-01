/**
 * The camera's still picture without React (chat-media-input-2026-10-24.md,
 * H1): the size it is sent at, and the file it becomes. A picture goes to the
 * model at the size the analysis uses for every still (the long side at most
 * 1536 px, as `ai-analysis-image-is-not-the-original` says), not at the
 * sensor's.
 */

/** The longest side of a picture sent from the camera. */
const CAMERA_MAX_SIDE = 1536;

/** JPEG quality of the picture: a photo of a page stays readable. */
const CAMERA_JPEG_QUALITY = 0.9;

/** `width` × `height` shrunk to `maxSide` on the long side, never enlarged; whole pixels, at least 1. */
export const fitWithin = (width: number, height: number, maxSide: number = CAMERA_MAX_SIDE): { width: number; height: number } => {
    if (!(width > 0) || !(height > 0)) return { width: 1, height: 1 };
    const scale = Math.min(1, maxSide / Math.max(width, height));
    return { width: Math.max(1, Math.round(width * scale)), height: Math.max(1, Math.round(height * scale)) };
};

/**
 * What a shared camera frame leaves in a conversation in place of the
 * picture: a marker row with this MIME type (the server's `CAMERA_FRAME_MIME`),
 * no bytes. The bubble says "camera image (not saved)" for it.
 */
export const CAMERA_FRAME_MIME = 'application/x-camera-frame';
export const CAMERA_FRAME_NAME = 'camera-frame';

/** JPEG quality of a frame sent while talking: smaller than a photo, the model reads it as a description. */
const LIVE_FRAME_JPEG_QUALITY = 0.7;

const two = (value: number) => String(value).padStart(2, '0');

/** `camera-20261024-093015.jpg`: the file's name from the time it was taken. */
export const cameraFileName = (at: Date): string =>
    `camera-${at.getFullYear()}${two(at.getMonth() + 1)}${two(at.getDate())}-${two(at.getHours())}${two(at.getMinutes())}${two(at.getSeconds())}.jpg`;

/**
 * The current frame of `video` as a JPEG data URL at most {@link CAMERA_MAX_SIDE}
 * on a side, and its size in bytes; `null` without a frame yet. Sent with the
 * next request and not kept (chat-media-input-2026-10-24.md, H2).
 */
export const captureFrameDataUrl = (video: HTMLVideoElement): { dataUrl: string; size: number } | null => {
    if (video.videoWidth === 0 || video.videoHeight === 0) return null;
    const size = fitWithin(video.videoWidth, video.videoHeight);
    const canvas = document.createElement('canvas');
    canvas.width = size.width;
    canvas.height = size.height;
    const context = canvas.getContext('2d');
    if (!context) return null;
    context.drawImage(video, 0, 0, size.width, size.height);
    const dataUrl = canvas.toDataURL('image/jpeg', LIVE_FRAME_JPEG_QUALITY);
    // base64 is 4/3 of the bytes.
    const comma = dataUrl.indexOf(',');
    return comma < 0 ? null : { dataUrl, size: Math.floor(((dataUrl.length - comma - 1) * 3) / 4) };
};

/**
 * The picture in `video`'s current frame, as a JPEG file at most
 * {@link CAMERA_MAX_SIDE} on a side. `null` when the video has no frame yet
 * or the browser cannot draw it.
 */
export const captureFrame = async (video: HTMLVideoElement, at: Date = new Date()): Promise<File | null> => {
    if (video.videoWidth === 0 || video.videoHeight === 0) return null;
    const size = fitWithin(video.videoWidth, video.videoHeight);
    const canvas = document.createElement('canvas');
    canvas.width = size.width;
    canvas.height = size.height;
    const context = canvas.getContext('2d');
    if (!context) return null;
    context.drawImage(video, 0, 0, size.width, size.height);
    const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/jpeg', CAMERA_JPEG_QUALITY));
    return blob ? new File([blob], cameraFileName(at), { type: 'image/jpeg', lastModified: at.getTime() }) : null;
};
