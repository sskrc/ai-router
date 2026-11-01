import { useMemo } from 'react';
import { useChatTransport, type ChatTransport } from './chatTransport';

/**
 * Which pictures the chat draws by itself.
 *
 * A reply, a sub-agent's report and a tool's image results are what the
 * model wrote or a search or an MCP server returned, so a picture in them
 * loads with no click. `isLocalImageSrc` (imagePolicy.ts, SR-6) let every
 * URL of this origin through, and a same-origin GET carries the session
 * cookie: `![](/api/auth/logout)` logged the reader out each time the
 * conversation opened (security-review-fixes-2026-10-07.md SC-53). The tool trace's
 * image grid did not ask at all, and loaded what a search or an MCP server
 * named from anywhere (SC-52).
 *
 * The chat's own pictures are its attachments and figures, served where the
 * transport says (`attachmentUrl`), and `data:` / `blob:` ones this page made.
 * Anything else is a link the reader can choose to open.
 */
export const isChatImageSrc = (
    src: string,
    attachmentUrl: ChatTransport['attachmentUrl'],
    origin: string = window.location.origin,
): boolean => {
    let url: URL;
    try {
        url = new URL(src, `${origin}/`);
    } catch {
        return false;
    }
    if (url.protocol === 'data:') return true;
    // A `blob:` URL carries the origin that made it.
    if (url.protocol === 'blob:') return url.origin === origin;
    if (url.origin !== origin || url.search !== '' || url.hash !== '') return false;
    // A transport whose `attachmentUrl` throws (one that serves no pictures) serves none: not the chat's own
    // (a throw here is a throw while a message is drawn, RS-24).
    let attachments: string;
    try {
        attachments = new URL(attachmentUrl('_'), `${origin}/`).pathname.slice(0, -1);
    } catch {
        return false;
    }
    // `data:,` and the like name no place of this origin.
    if (attachments === '') return false;
    const id = url.pathname.startsWith(attachments) ? url.pathname.slice(attachments.length) : '';
    return id !== '' && !id.includes('/');
};

/**
 * The pictures of a conversation as a part of it draws them: where its own
 * are served (`attachmentUrl`), and the check for any other (`mayLoad`, the
 * `allowImageSrc` a Markdown preview is handed).
 */
export interface ChatPictures {
    attachmentUrl: ChatTransport['attachmentUrl'];
    mayLoad: (src: string, origin?: string) => boolean;
}

export const chatPictures = (attachmentUrl: ChatTransport['attachmentUrl']): ChatPictures => ({
    attachmentUrl,
    mayLoad: (src, origin) => isChatImageSrc(src, attachmentUrl, origin),
});

/** The pictures of the transport the chat sits on, one value for as long as it is (the previews handed `mayLoad` are memoized on it). */
export const useChatPictures = (): ChatPictures => {
    const { attachmentUrl } = useChatTransport();
    return useMemo(() => chatPictures(attachmentUrl), [attachmentUrl]);
};

/**
 * Whether the camera button is shown (chat-media-input-2026-10-24.md, H1).
 *
 * A model that takes no images still gets a picture: the backend has a
 * caption row turn it into words first (`model_supports_images`). So the
 * button is off only when the active model takes no images (`images: false`,
 * which is the server's answer, not a guess from the name) and no row is
 * checked for captions. A model not asked yet (`null`) is no reason to hide it.
 */
export const cameraOffered = (
    active: { images: boolean | null } | undefined,
    rows: ReadonlyArray<{ caption: boolean }>,
): boolean => active?.images !== false || rows.some((row) => row.caption);
