import { describe, expect, it } from 'vitest';
import { chatJobId, chatJobSeed } from '../useChatJobs';

describe('chat jobs', () => {
    it('reads the id', () => {
        expect(chatJobId({ job_id: ' j1 ' })).toBe('j1');
        expect(chatJobId({})).toBe('');
    });

    it('reads a job from the tool event and the executed operation alike', () => {
        expect(chatJobSeed({ job_id: 'u1', kind: 'upscale', source: '/pics/a.png', output_name: 'a__upscaled-x4.png', save_to_storage: false })).toEqual({
            id: 'u1',
            kind: 'upscale',
            source_name: 'a.png',
            outputs: [{ name: 'a__upscaled-x4.png', uuid: null, ready: false }],
            save_to_storage: false,
        });
        expect(chatJobSeed({ job_id: 'c1', kind: 'conversion', source: '/v.mov', output_name: 'v.mp4' })).toMatchObject({
            id: 'c1',
            kind: 'conversion',
            source_name: 'v.mov',
            save_to_storage: true,
        });
        expect(chatJobSeed({ job_id: 's1', kind: 'separation', output_name: '' })).toMatchObject({ kind: 'separation', source_name: null, outputs: [] });
        expect(chatJobSeed({ job_id: 'x1', kind: 'nonsense' }).kind).toBe('conversion');
    });
});
