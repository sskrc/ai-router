import { describe, expect, it } from 'vitest';
import { presentedThumbnailIds } from '../presentedThumbnails';
import { appFilesOf } from '../chatMessages';
import type { Message } from '../chatTypes';

const answer = (rows: unknown[]): Message => ({ role: 'assistant', content: '', presentedFiles: appFilesOf(rows) });

describe('presentedThumbnailIds', () => {
    it('names the files of the thread by the app\'s ids, folders left out', () => {
        const ids = presentedThumbnailIds([
            answer([
                { id: '7', name: 'graph.png', kind: 'image' },
                { id: '8', name: 'clip.mp4' },
            ]),
            { role: 'user', content: 'hi' },
            answer([
                { id: '9', name: 'report.pdf', kind: 'document' },
                { id: '10', name: 'out', kind: 'folder' },
                // The same file pointed at again.
                { id: '7', name: 'graph.png', kind: 'image' },
            ]),
        ]);
        // Which of them ever has a picture is the app's to know.
        expect([...ids].sort()).toEqual(['7', '8', '9']);
    });
});
