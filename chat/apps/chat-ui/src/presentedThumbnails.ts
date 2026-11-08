import type { Message } from './chatTypes';

/**
 * The ids of the files of the app's that the thread's answers pointed at,
 * those of the kind `'folder'` left out: the files whose thumbnails the app
 * may draw.
 *
 * The app keeps them current (`ChatHost.ThumbnailSync`): a file the model
 * wrote in this turn is presented before its thumbnail exists. Which of them
 * ever has one is the app's to know.
 */
export const presentedThumbnailIds = (messages: readonly Message[]): ReadonlySet<string> => {
    const ids = new Set<string>();
    for (const message of messages) {
        for (const file of message.presentedFiles ?? []) {
            if (file.kind !== 'folder') ids.add(file.id);
        }
    }
    return ids;
};
