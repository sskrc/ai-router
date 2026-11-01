import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import BackendRowCard from '../BackendRowCard';
import { parseModelIds } from '../modelIds';
import { SERVICE_KINDS, kindOf } from '../kinds';
import type { BackendRow } from '../kinds';
import type { RowStatus } from '../../../../api/types';

const render = (row: BackendRow, status?: RowStatus) =>
    renderToStaticMarkup(
        <BackendRowCard
            idPrefix="r"
            row={row}
            kind={kindOf(SERVICE_KINDS, row.service)}
            status={status}
            disabled={false}
            open
            onToggle={() => undefined}
            onRemove={() => undefined}
            onPatch={() => undefined}
            notices={[]}
            onUndo={() => undefined}
            serviceOptions={[]}
            groups={[{ name: row.group, members: [0] }]}
            describeGroup={() => ''}
            onServiceChange={() => undefined}
        />,
    );

const status = (patch: Partial<RowStatus>): RowStatus => ({
    id: 'a', service: 'ollama', reach: 'this_machine', liveness: 'up', latency_ms: null, error: null, busy: null, loaded: true, ...patch,
});

describe('BackendRowCard', () => {
    // security-review-fixes-2026-10-06.md SR-25: each model row says whether its
    // reads wait for a click.
    it('offers the confirm-reads choice on model rows only', () => {
        const model = render({ service: 'ollama', url: 'http://100.119.12.1:11434', group: 'remote1', model: 'm', id: 'a' });
        expect(model).toContain('rowEditor.fields.confirmReads');
        const whisper = render({ service: 'whisper', url: 'http://127.0.0.1:8604', group: 'gpu1', id: 'w' });
        expect(whisper).not.toContain('rowEditor.fields.confirmReads');
    });

    it('shows no temperature on anthropic', () => {
        const anthropic = render({ service: 'anthropic', url: 'https://api.anthropic.com', group: 'cloud', model: 'c', id: 'b' });
        expect(anthropic).not.toContain('rowEditor.fields.temperature');
    });

    it('hides the depth when the row does not think', () => {
        const row: BackendRow = { service: 'ollama', url: 'http://127.0.0.1:11434', group: 'gpu1', model: 'm', id: 'a', thinking: 'none' };
        expect(render(row, status({}))).not.toContain('rowEditor.fields.thinkingLevel');
        expect(render({ ...row, thinking: 'always' }, status({}))).toContain('rowEditor.fields.thinkingLevel');
    });

    it('shows each generator only the limits its service takes', () => {
        const image = render({ service: 'image-gen', url: 'http://192.168.5.4:9001', group: 'remote1', id: 'g', max_images: 6, license_note: 'FLUX.2 [klein] 4B' });
        expect(image).toContain('rowEditor.fields.maxImages');
        expect(image).toContain('rowEditor.fields.maxImageSide');
        expect(image).toContain('value="FLUX.2 [klein] 4B"');
        expect(image).not.toContain('rowEditor.fields.maxDuration');
        const music = render({ service: 'music-gen', url: 'http://192.168.5.4:9000', group: 'remote1', id: 'm' });
        expect(music).toContain('rowEditor.fields.maxDuration');
        expect(music).not.toContain('rowEditor.fields.maxImages');
        expect(render({ service: 'whisper', url: 'http://127.0.0.1:8604', group: 'gpu1', id: 'w' })).not.toContain('rowEditor.blocks.limits');
    });

    it('gives a separation row its allowed models, and no other row', () => {
        const row: BackendRow = { service: 'separator', url: 'http://127.0.0.1:8606', group: 'gpu1', id: 's', allowed_models: ['UVR-MDX-NET-Inst_HQ_3', 'htdemucs'] };
        const html = render(row);
        expect(html).toContain('rowEditor.fields.allowedModels');
        expect(html).toContain('value="UVR-MDX-NET-Inst_HQ_3, htdemucs"');
        expect(html).not.toContain('rowEditor.fields.maxImages');
        expect(render({ service: 'kokoro', url: 'http://127.0.0.1:8605', group: 'gpu1', id: 'k' })).not.toContain('rowEditor.fields.allowedModels');
        expect(parseModelIds(' a, b  c,,a、d ')).toEqual(['a', 'b', 'c', 'd']);
    });

    // Every row has its key, whatever the service: the one the server at its URL
    // asks for (ai-backend-api-keys-2026-10-28.md). No row carries anyone else's,
    // so a public address is not warned about.
    it('gives every row its key field, with how the key travels', () => {
        for (const service of ['ollama', 'whisper', 'yomitoku', 'kokoro', 'separator', 'image-gen', 'music-gen']) {
            const html = render({ service, url: 'https://engine.example.org', group: 'remote1', id: 'o' }, status({ reach: 'hosted_api', service }));
            expect(html).toContain('rowEditor.fields.apiKey');
            expect(html).toContain('rowEditor.apiKey.hint');
            expect(html).not.toContain('publicWarning');
        }
        expect(render({ service: 'openai', url: 'https://api.openai.com/v1', group: 'cloud', model: 'g', id: 'c' })).toContain('rowEditor.apiKey.hintOpenAi');
        expect(render({ service: 'anthropic', url: 'https://api.anthropic.com', group: 'cloud', model: 'c', id: 'a' })).toContain('rowEditor.apiKey.hintAnthropic');
        const configured = render({ service: 'whisper', url: 'http://10.0.0.5:28090/whisper', group: 'remote1', id: 'w', api_key: '' });
        expect(configured).toContain('rowEditor.apiKey.configured');
    });

    // T (10-24): the admin ticks the depths users may choose, on a model row that thinks.
    it('offers the depths users may choose on a model row, not on a row that never thinks', () => {
        const model = render({ service: 'ollama', url: 'http://127.0.0.1:11434', group: 'gpu1', model: 'm', id: 'a', thinking_levels: ['low', 'high'] });
        expect(model).toContain('rowEditor.fields.thinkingLevels');
        const group = /aria-label="rowEditor.fields.thinkingLevels">(.*?)<\/div>/.exec(model)?.[1] ?? '';
        expect(group.match(/checked=""/g)).toHaveLength(2);
        expect(group).toContain('low');
        const none = render({ service: 'ollama', url: 'http://127.0.0.1:11434', group: 'gpu1', model: 'm', id: 'a', thinking: 'none' });
        expect(none).not.toContain('rowEditor.fields.thinkingLevels');
        const whisper = render({ service: 'whisper', url: 'http://127.0.0.1:8604', group: 'gpu1', id: 'w' });
        expect(whisper).not.toContain('rowEditor.fields.thinkingLevels');
    });

    // thinking-levels-all-2026-10-24.md: each family offers the depths its API takes, and
    // a row whose way of sending has no depth offers none.
    it('offers each family the depths its API takes', () => {
        const depths = (row: BackendRow) => {
            const html = render(row, status({ service: row.service }));
            const group = /aria-label="rowEditor.fields.thinkingLevels">(.*?)<\/div>/.exec(html)?.[1] ?? '';
            return Array.from(group.matchAll(/<span>([a-z]+)<\/span>/g), (match) => match[1]);
        };
        expect(depths({ service: 'ollama', url: 'http://127.0.0.1:11434', group: 'gpu1', model: 'm', id: 'a' })).toEqual(['low', 'medium', 'high']);
        expect(depths({ service: 'openai', url: 'https://api.openai.com/v1', group: 'cloud', model: 'g', id: 'b', thinking: 'toggle' }))
            .toEqual(['minimal', 'low', 'medium', 'high', 'xhigh']);
        expect(depths({ service: 'anthropic', url: 'https://api.anthropic.com', group: 'cloud', model: 'c', id: 'c', thinking: 'always' }))
            .toEqual(['low', 'medium', 'high', 'xhigh', 'max']);
        expect(depths({ service: 'openai', url: 'http://127.0.0.1:8080/v1', group: 'gpu1', model: 'q', id: 'd', thinking: 'toggle', thinking_wire: 'chat_template_kwargs' })).toEqual([]);
    });
});
