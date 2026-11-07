import { describe, expect, it } from 'vitest';
import { presentedThumbnailInos } from '../presentedThumbnails';
import { presentedFilesFromUploaded } from '../chatMessages';
import type { Message } from '../chatTypes';

const answer = (presentedFiles: Message['presentedFiles']): Message => ({ role: 'assistant', content: '', presentedFiles });

describe('presentedThumbnailInos', () => {
    it('watches the cards that can get a thumbnail', () => {
        const inos = presentedThumbnailInos([
            answer([
                { path: '/w/graph.png', filename: 'graph.png', ino: 7 },
                { path: '/w/clip.mp4', filename: 'clip.mp4', ino: 8 },
            ]),
            { role: 'user', content: 'hi' },
            answer([
                { path: '/w/report.pdf', filename: 'report.pdf', ino: 9 },
                { path: '/w/out', filename: 'out', ino: 10, is_dir: true },
                { path: '/w/old.png', filename: 'old.png' },
                { path: '/w/zero.png', filename: 'zero.png', ino: 0 },
            ]),
        ]);
        expect([...inos].sort()).toEqual([7, 8]);
    });
});

describe('file cards carry the inode', () => {
    it('reads them from a download', () => {
        const [file] = presentedFilesFromUploaded([{ path: '/dl/v.mp4', uuid: 'u', ino: 12, content_version: 1 }]);
        expect(file.ino).toBe(12);
        expect(file.content_version).toBe(1);
    });
});
