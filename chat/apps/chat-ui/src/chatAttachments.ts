import type { ChatAttachment, ChatAttachmentPayload } from './chatTypes';
import type { ChatJobOutput } from '@sskrc/chat-types/chatJobs';
import type { ChatTransport } from './chatTransport';
import { randomUUID } from '@sskrc/ui-kit/utils/randomId';
import { CAMERA_FRAME_MIME, CAMERA_FRAME_NAME } from './cameraCapture';

/**
 * Turning a dropped or pasted file into something the chat can send.
 *
 * Which extensions count as text, image or document; the size ceilings that
 * keep a paste from blowing past the request limit; base64 encoding; and the
 * heuristic that decides whether bytes that claim to be text really are.
 *
 * Pure: no React, no network — and the size limits in particular are worth
 * pinning down in a test rather than discovering at upload time.
 */

export const TEXT_ATTACHMENT_EXTENSIONS = new Set([
    'txt', 'md', 'markdown', 'json', 'jsonl', 'csv', 'tsv', 'yaml', 'yml', 'toml', 'ini', 'cfg', 'conf',
    'log', 'xml', 'html', 'htm', 'css', 'js', 'jsx', 'ts', 'tsx', 'py', 'rs', 'go', 'java', 'c', 'cc',
    'cpp', 'h', 'hpp', 'cs', 'rb', 'php', 'sh', 'bash', 'zsh', 'fish', 'ps1', 'bat', 'cmd', 'sql',
    'diff', 'patch', 'tex', 'svg'
]);
export const IMAGE_ATTACHMENT_EXTENSIONS = new Set(['png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp', 'tif', 'tiff', 'heic', 'heif']);
export const DOCUMENT_ATTACHMENT_EXTENSIONS = new Set(['pdf', 'doc', 'docx', 'ppt', 'pptx', 'xls', 'xlsx', 'odt', 'ods', 'odp', 'rtf']);
/**
 * Recordings go to the upload endpoint rather than into the request
 * (chat-media-input-2026-09-25.md). The server decides for itself from the
 * MIME type and its own extension lists; these only have to catch what a
 * browser leaves without a MIME type.
 */
const AUDIO_ATTACHMENT_EXTENSIONS = new Set([
    'mp3', 'm4a', 'aac', 'wav', 'flac', 'ogg', 'oga', 'opus', 'wma', 'aif', 'aiff', 'amr', 'mka', 'weba', 'caf',
]);
const VIDEO_ATTACHMENT_EXTENSIONS = new Set([
    'mp4', 'm4v', 'mov', 'mkv', 'webm', 'avi', 'wmv', 'flv', '3gp', '3g2', 'mts', 'm2ts', 'ts', 'mpg', 'mpeg', 'ogv',
]);
const MIME_BY_EXTENSION: Record<string, string> = {
    png: 'image/png',
    jpg: 'image/jpeg',
    jpeg: 'image/jpeg',
    webp: 'image/webp',
    gif: 'image/gif',
    bmp: 'image/bmp',
    tif: 'image/tiff',
    tiff: 'image/tiff',
    heic: 'image/heic',
    heif: 'image/heif',
    pdf: 'application/pdf',
    doc: 'application/msword',
    docx: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
    ppt: 'application/vnd.ms-powerpoint',
    pptx: 'application/vnd.openxmlformats-officedocument.presentationml.presentation',
    xls: 'application/vnd.ms-excel',
    xlsx: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
    odt: 'application/vnd.oasis.opendocument.text',
    ods: 'application/vnd.oasis.opendocument.spreadsheet',
    odp: 'application/vnd.oasis.opendocument.presentation',
    rtf: 'application/rtf',
    mp3: 'audio/mpeg',
    m4a: 'audio/mp4',
    aac: 'audio/aac',
    wav: 'audio/wav',
    flac: 'audio/flac',
    ogg: 'audio/ogg',
    opus: 'audio/opus',
    mp4: 'video/mp4',
    m4v: 'video/mp4',
    mov: 'video/quicktime',
    mkv: 'video/x-matroska',
    webm: 'video/webm',
};

export const MAX_TEXT_ATTACHMENT_BYTES = 512 * 1024;
export const MAX_TOTAL_TEXT_ATTACHMENT_BYTES = 1024 * 1024;
export const MAX_BINARY_ATTACHMENT_BYTES = 12 * 1024 * 1024;
export const MAX_TOTAL_BINARY_ATTACHMENT_BYTES = 24 * 1024 * 1024;
export const MAX_IMAGE_ATTACHMENTS = 4;
/** The server's default `AI_CHAT_MEDIA_ATTACHMENT_MAX_BYTES`; it enforces its own. */
const MAX_MEDIA_ATTACHMENT_BYTES = 2 * 1024 * 1024 * 1024;

/** `audio` / `video` for a file the upload endpoint should take, else `null`. */
export const mediaKindForFile = (mime: string, ext: string): 'audio' | 'video' | null => {
    const lower = mime.toLowerCase();
    if (lower.startsWith('video/')) return 'video';
    if (lower.startsWith('audio/')) return 'audio';
    if (VIDEO_ATTACHMENT_EXTENSIONS.has(ext)) return 'video';
    if (AUDIO_ATTACHMENT_EXTENSIONS.has(ext)) return 'audio';
    return null;
};

/**
 * Whether an attachment is a recording, however it got here: from the
 * composer (`kind` says so) or back from the server, which stores it as a
 * `document` with its real MIME type.
 */
export const mediaKindOfAttachment = (
    attachment: Pick<ChatAttachment, 'kind' | 'mime' | 'name'>,
): 'audio' | 'video' | null => {
    if (attachment.kind === 'audio' || attachment.kind === 'video') return attachment.kind;
    if (attachment.kind !== 'document') return null;
    const lower = (attachment.mime || '').toLowerCase();
    if (lower.startsWith('video/')) return 'video';
    if (lower.startsWith('audio/')) return 'audio';
    return null;
};

/** `M:SS`, or `H:MM:SS` from an hour on — the server's own format. */
export const formatDuration = (seconds: number) => {
    if (!Number.isFinite(seconds) || seconds < 0) return '0:00';
    const total = Math.floor(seconds);
    const hours = Math.floor(total / 3600);
    const minutes = Math.floor(total / 60) % 60;
    const secs = total % 60;
    const pad = (value: number) => String(value).padStart(2, '0');
    return hours > 0 ? `${hours}:${pad(minutes)}:${pad(secs)}` : `${minutes}:${pad(secs)}`;
};
export const formatBytes = (bytes: number) => {
    if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
    const units = ['B', 'KB', 'MB', 'GB'];
    let value = bytes;
    let index = 0;
    while (value >= 1024 && index < units.length - 1) {
        value /= 1024;
        index += 1;
    }
    return index === 0 ? `${Math.round(value)} ${units[index]}` : `${value.toFixed(1)} ${units[index]}`;
};

export const fileExtension = (name: string) => {
    const part = name.split('.').pop();
    return part && part !== name ? part.toLowerCase() : '';
};

export const mimeForFile = (file: File, ext = fileExtension(file.name)) => file.type || MIME_BY_EXTENSION[ext] || 'application/octet-stream';

const attachmentIdForFile = (file: File) => `${file.name}-${file.size}-${file.lastModified}-${randomUUID()}`;

export const revokeAttachmentPreviewUrl = (previewUrl?: string) => {
    if (!previewUrl || !previewUrl.startsWith('blob:')) return;
    try {
        URL.revokeObjectURL(previewUrl);
    } catch {
        // Ignore invalid or already-revoked blob URLs.
    }
};

export const arrayBufferToBase64 = (buffer: ArrayBuffer) => {
    const bytes = new Uint8Array(buffer);
    const chunkSize = 0x8000;
    let binary = '';
    for (let index = 0; index < bytes.length; index += chunkSize) {
        binary += String.fromCharCode(...bytes.subarray(index, index + chunkSize));
    }
    return btoa(binary);
};

export const looksLikeText = (text: string) => {
    if (text.includes('\u0000')) return false;
    const sample = text.slice(0, 4096);
    if (!sample) return true;
    const suspicious = [...sample].filter((ch) => {
        const code = ch.charCodeAt(0);
        return code < 9 || (code > 13 && code < 32);
    }).length;
    return suspicious / sample.length < 0.02;
};

const readAsDataUrlWithFileReader = (file: File) => new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result || ''));
    reader.onerror = () => reject(reader.error || new Error('Failed to read file'));
    reader.readAsDataURL(file);
});

const readAsDataUrl = async (file: File, mime: string) => {
    try {
        const value = await readAsDataUrlWithFileReader(file);
        if (value.startsWith('data:')) return value;
    } catch {
        // Fall through to arrayBuffer; some OS-provided screenshot files fail FileReader sporadically.
    }
    const buffer = await file.arrayBuffer();
    return `data:${mime || 'application/octet-stream'};base64,${arrayBufferToBase64(buffer)}`;
};

/** The marker a shared camera frame leaves in the conversation (what the server records too). */
export const cameraFrameMarker = (id: string): ChatAttachment => ({
    id,
    kind: 'text',
    name: CAMERA_FRAME_NAME,
    mime: CAMERA_FRAME_MIME,
    size: 0,
});

/** Whether `attachment` is that marker. */
export const isCameraFrameMarker = (attachment: Pick<ChatAttachment, 'mime'>): boolean => attachment.mime === CAMERA_FRAME_MIME;

/**
 * The id the server holds the file under, when it holds it: an attachment
 * read back from a conversation, a recording sent ahead, a file a tool made
 * (all drawn from the server's copy). A file still in the composer, a file of
 * the app's, and the marker a camera frame leaves are not saved into the app
 * by it (chat-files-2026-10-30.md U6c).
 */
export const serverFileId = (
    attachment: Pick<ChatAttachment, 'id' | 'mime' | 'previewUrl'>,
    attachmentUrl: ChatTransport['attachmentUrl'],
): string | null => {
    if (isCameraFrameMarker(attachment)) return null;
    return attachment.previewUrl === attachmentUrl(attachment.id) ? attachment.id : null;
};

export const restoreAttachmentForEditing = (attachment: ChatAttachment): ChatAttachment | null => {
    // A camera frame was never kept: editing the message does not bring it back.
    if (isCameraFrameMarker(attachment)) return null;
    // A recording is not put back: editing drops the message it belongs to,
    // and its file with it, and re-sending would mean fetching a video back
    // as a data URL. The composer says to attach it again.
    if (mediaKindOfAttachment(attachment)) return null;
    const base = {
        id: attachment.id || randomUUID(),
        kind: attachment.kind,
        name: attachment.name || 'Attachment',
        mime: attachment.mime || 'application/octet-stream',
        size: typeof attachment.size === 'number' ? attachment.size : 0,
        truncated: attachment.truncated,
    };

    if (attachment.kind === 'text') {
        if (typeof attachment.content !== 'string') return null;
        return {
            ...base,
            content: attachment.content,
        };
    }

    if (typeof attachment.dataUrl !== 'string' || !attachment.dataUrl.startsWith('data:')) {
        return null;
    }

    return {
        ...base,
        dataUrl: attachment.dataUrl,
        previewUrl: attachment.kind === 'image'
            ? attachment.previewUrl || attachment.dataUrl
            : attachment.previewUrl,
    };
};

/**
 * The composer's attachments after the server refused a message (PA-194):
 * what was sent comes back in front of anything attached since. Sending
 * revoked an image's object URL, so it previews from its data URL.
 */
export const attachmentsBackInComposer = (
    sent: ChatAttachment[],
    current: ChatAttachment[],
): ChatAttachment[] => {
    const present = new Set(current.map((attachment) => attachment.id));
    const back = sent
        .filter((attachment) => !present.has(attachment.id))
        .map((attachment) => (
            attachment.kind === 'image' && attachment.dataUrl
                ? { ...attachment, previewUrl: attachment.dataUrl }
                : attachment
        ));
    return back.length === 0 ? current : [...back, ...current];
};

/**
 * A sent message's attachments, back in the composer for editing it.
 *
 * Attachments of a conversation read from the server carry URLs, not bytes:
 * images and documents are fetched back as data URLs, and a text attachment
 * holds only the stored 512-character preview, so its whole text is fetched
 * (PA-246). When that fails, the preview goes back marked as truncated, so
 * the model is told the file was cut instead of reading the start as all of
 * it. A recording is not fetched back (it can be gigabytes); the caller says
 * to attach it again.
 */
export const restoreAttachmentsForEditing = async (
    attachments: ChatAttachment[],
    fetchBack: {
        text: (id: string) => Promise<string | null>;
        dataUrl: (id: string, mime: string) => Promise<string | null>;
    },
): Promise<ChatAttachment[]> => {
    const restored = await Promise.all(attachments.map(async (attachment) => {
        if (mediaKindOfAttachment(attachment)) return null;
        if (attachment.kind === 'text') {
            if (!attachment.partialContent) return restoreAttachmentForEditing(attachment);
            const whole = await fetchBack.text(attachment.id);
            return restoreAttachmentForEditing(
                whole === null ? { ...attachment, truncated: true } : { ...attachment, content: whole },
            );
        }
        const direct = restoreAttachmentForEditing(attachment);
        if (direct) return direct;
        const dataUrl = await fetchBack.dataUrl(attachment.id, attachment.mime);
        return dataUrl ? restoreAttachmentForEditing({ ...attachment, dataUrl }) : null;
    }));
    return restored.filter((attachment): attachment is ChatAttachment => Boolean(attachment));
};

/** A file the composer did not take: the reason's translation key under `chat.attachments`, and the file. */
export interface AttachmentRefusal {
    reason: 'tooLarge' | 'extraImageIgnored' | 'readFailed' | 'unsupported';
    name: string;
}

const isDocumentFile = (mime: string, ext: string) => {
    const lower = mime.toLowerCase();
    return DOCUMENT_ATTACHMENT_EXTENSIONS.has(ext)
        || lower === 'application/pdf'
        || lower === 'application/msword'
        || lower === 'application/rtf'
        || lower === 'text/rtf'
        || lower.includes('officedocument')
        || lower.startsWith('application/vnd.oasis.opendocument')
        || lower.startsWith('application/vnd.ms-');
};

/**
 * Files dropped, pasted or picked, as composer attachments after the ones
 * already there (`current`), within the count and size ceilings. A
 * recording is not read: it comes back with the file to upload ahead of the
 * message. What did not fit or could not be read comes back as a refusal.
 */
export const readAttachmentFiles = async (files: File[], current: ChatAttachment[]) => {
    const attachments: ChatAttachment[] = [];
    const uploads: Array<{ id: string; file: File }> = [];
    const refusals: AttachmentRefusal[] = [];
    let imageCount = current.filter((attachment) => attachment.kind === 'image').length;
    let totalTextBytes = current
        .filter((attachment) => attachment.kind === 'text')
        .reduce((sum, attachment) => sum + attachment.size, 0);
    let totalBinaryBytes = current
        .filter((attachment) => attachment.kind === 'image' || attachment.kind === 'document')
        .reduce((sum, attachment) => sum + attachment.size, 0);
    const refuse = (reason: AttachmentRefusal['reason'], file: File) => refusals.push({ reason, name: file.name });

    for (const file of files) {
        const ext = fileExtension(file.name);
        const mime = mimeForFile(file, ext);
        const mediaKind = mediaKindForFile(mime, ext);
        if (mediaKind) {
            if (file.size > MAX_MEDIA_ATTACHMENT_BYTES) {
                refuse('tooLarge', file);
                continue;
            }
            const id = attachmentIdForFile(file);
            attachments.push({ id, kind: mediaKind, name: file.name, mime, size: file.size, uploadState: 'uploading', uploadProgress: 0 });
            uploads.push({ id, file });
            continue;
        }
        const isImage = mime.startsWith('image/') || IMAGE_ATTACHMENT_EXTENSIONS.has(ext);
        if (isImage || isDocumentFile(mime, ext)) {
            if (isImage && imageCount >= MAX_IMAGE_ATTACHMENTS) {
                refuse('extraImageIgnored', file);
                continue;
            }
            if (file.size > MAX_BINARY_ATTACHMENT_BYTES || totalBinaryBytes + file.size > MAX_TOTAL_BINARY_ATTACHMENT_BYTES) {
                refuse('tooLarge', file);
                continue;
            }
            try {
                const dataUrl = await readAsDataUrl(file, mime);
                const base = { id: attachmentIdForFile(file), name: file.name, mime, size: file.size, dataUrl };
                if (isImage) {
                    let previewUrl = dataUrl;
                    try {
                        previewUrl = URL.createObjectURL(file);
                    } catch {
                        previewUrl = dataUrl;
                    }
                    attachments.push({ ...base, kind: 'image', previewUrl });
                    imageCount += 1;
                } else {
                    attachments.push({ ...base, kind: 'document' });
                }
                totalBinaryBytes += file.size;
            } catch {
                refuse('readFailed', file);
            }
            continue;
        }

        const isKnownText = mime.startsWith('text/') || TEXT_ATTACHMENT_EXTENSIONS.has(ext);
        const remainingBytes = Math.max(0, MAX_TOTAL_TEXT_ATTACHMENT_BYTES - totalTextBytes);
        if (remainingBytes <= 0) {
            refuse('tooLarge', file);
            continue;
        }
        if (!isKnownText && file.size > MAX_TEXT_ATTACHMENT_BYTES) {
            refuse('unsupported', file);
            continue;
        }
        const readBytes = Math.min(file.size, MAX_TEXT_ATTACHMENT_BYTES, remainingBytes);
        try {
            const text = await file.slice(0, readBytes).text();
            if (!looksLikeText(text)) {
                refuse('unsupported', file);
                continue;
            }
            attachments.push({
                id: attachmentIdForFile(file),
                kind: 'text',
                name: file.name,
                mime,
                size: file.size,
                content: text,
                truncated: readBytes < file.size,
            });
            totalTextBytes += readBytes;
        } catch {
            refuse('readFailed', file);
        }
    }
    return { attachments, uploads, refusals };
};

/** The attachments as a turn's request carries them (`ChatTurnRequest.attachments`); a recording is named by its upload, which has the bytes. */
export const attachmentPayloads = (attachments: ChatAttachment[]): ChatAttachmentPayload[] => (
    attachments.flatMap<ChatAttachmentPayload>((attachment) => {
        const mediaKind = mediaKindOfAttachment(attachment);
        if (mediaKind) {
            if (!attachment.uploadId) return [];
            return [{ kind: mediaKind, name: attachment.name, mime: attachment.mime, size: attachment.size, upload_id: attachment.uploadId }];
        }
        if (attachment.kind === 'image' || attachment.kind === 'document') {
            if (!attachment.dataUrl) return [];
            return [{
                kind: attachment.kind,
                name: attachment.name,
                mime: attachment.mime,
                size: attachment.size,
                data: attachment.dataUrl,
                ...(attachment.live ? { live: true as const } : {}),
            }];
        }
        return [{
            kind: 'text',
            name: attachment.name,
            mime: attachment.mime,
            size: attachment.size,
            content: attachment.content || '',
            truncated: Boolean(attachment.truncated),
        }];
    })
);

/**
 * The attachments as the sent message's bubble shows them. A recording is
 * filed under its upload id once the turn starts, so the bubble plays it
 * from there; a picture shows its bytes.
 */
export const sentAttachments = (attachments: ChatAttachment[], attachmentUrl: ChatTransport['attachmentUrl']): ChatAttachment[] => attachments.map((attachment) => {
    // A shared camera frame is not shown back: the bubble gets the marker the
    // server records, whose bytes are nowhere.
    if (attachment.live) return cameraFrameMarker(attachment.id);
    if (mediaKindOfAttachment(attachment) && attachment.uploadId) {
        return { ...attachment, id: attachment.uploadId, previewUrl: attachmentUrl(attachment.uploadId) };
    }
    return {
        ...attachment,
        previewUrl: attachment.kind === 'image' ? attachment.dataUrl || attachment.previewUrl : attachment.previewUrl,
    };
});

/** Pictures a browser draws: a HEIC or a TIFF a job made is left to the app's viewer. */
const DRAWN_IMAGE_EXTENSIONS = new Set(['png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp']);

/** The type the backend gives a score in ABC notation (`media_types.rs`). */
const SCORE_MIME = 'text/vnd.abc';

/**
 * Whether an attachment is a score in ABC notation (a music generation's
 * `.abc`), which the chat offers to open in the score viewer.
 */
export const isScoreAttachment = (attachment: Pick<ChatAttachment, 'mime' | 'name'>) =>
    (attachment.mime || '').toLowerCase().split(';')[0].trim() === SCORE_MIME || fileExtension(attachment.name) === 'abc';

/**
 * The pictures, sounds and scores a finished job made (filed, so with an
 * id), as attachments the chat draws under the job's row (a separation's
 * stems, an upscale). They are files of the app's, which the app took in
 * (`ChatJobOutput.uuid` is the app's id of one) and its transport serves
 * (`fileUrl`); the size is not known here, so none is shown.
 */
export const jobOutputAttachments = (outputs: ChatJobOutput[], fileUrl: ChatTransport['fileUrl']): ChatAttachment[] => outputs.flatMap((output): ChatAttachment[] => {
    const id = output.uuid;
    if (!id) return [];
    const ext = fileExtension(output.name);
    const previewUrl = fileUrl(id);
    if (ext === 'abc') {
        return [{ id, kind: 'document', name: output.name, mime: SCORE_MIME, size: 0, previewUrl, appFileId: id }];
    }
    const image = DRAWN_IMAGE_EXTENSIONS.has(ext);
    if (!image && !AUDIO_ATTACHMENT_EXTENSIONS.has(ext)) return [];
    return [{
        id,
        kind: image ? 'image' : 'audio',
        name: output.name,
        mime: MIME_BY_EXTENSION[ext] || '',
        size: 0,
        previewUrl,
        appFileId: id,
    }];
});
