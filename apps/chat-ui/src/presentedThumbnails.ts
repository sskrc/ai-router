import { hasServerThumbnail } from '@rag-system/ui-kit/utils/fileUtils';
import type { Message } from './chatTypes';

/**
 * The inodes of the thread's file cards whose thumbnail the server makes.
 * A folder, a card without an inode (a path the server could not resolve)
 * and a type with no thumbnail are left out: nothing would ever arrive.
 *
 * The host keeps them current (`ChatHost.PresentedThumbnailSync`): a file the
 * model wrote in this turn is presented before its thumbnail exists.
 */
export const presentedThumbnailInos = (messages: readonly Message[]): ReadonlySet<number> => {
    const inos = new Set<number>();
    for (const message of messages) {
        for (const file of message.presentedFiles ?? []) {
            if (typeof file.ino !== 'number' || file.ino <= 0 || file.is_dir) continue;
            if (!hasServerThumbnail(file.filename || file.path)) continue;
            inos.add(file.ino);
        }
    }
    return inos;
};
