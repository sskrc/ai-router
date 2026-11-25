import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import ServerPane from '../ServerPane';
import ModelPane from '../ModelPane';
import { parseModelIds } from '../../../endpoints/editor/modelIds';
import type { BackendRow } from '../../../endpoints/editor/kinds';
import { serversOf } from '../../../endpoints/editor/serverModel';
import type { AdminApi } from '../../../../api/client';
import type { Checked, RowStatus } from '../../../../api/types';

// The per-kind field rules of the models tree's panes (admin-tree-2026-11-22.md), moved from the old server card.

type ModelProps = Partial<React.ComponentProps<typeof ModelPane>>;

/** One model's pane. */
const drawModel = (row: BackendRow, props: ModelProps = {}) => renderToStaticMarkup(
    <ModelPane row={row} status={undefined} disabled={false} unloadWay={false} unloadReady={false} failure={undefined} failuresKnown={false} now={0}
        onPatch={() => undefined} onUnload={() => undefined} onRemove={() => undefined} onSelectServer={() => undefined} {...props} />,
);

/** A server's pane, and the pane of each of its models (a chat server's models are their own nodes). */
const renderRows = (rows: BackendRow[], status?: RowStatus, saved: BackendRow[] = rows, keyNeeded = false) => {
    const server = serversOf(rows)[0];
    const statuses = new Map(status ? [[status.id, status]] : []);
    const pane = renderToStaticMarkup(
        <ServerPane
            api={{} as AdminApi}
            server={server}
            rows={rows}
            saved={saved}
            taken={[]}
            statuses={statuses}
            disabled={false}
            keyNeeded={keyNeeded}
            groups={[{ name: rows[0].group, members: [0] }]}
            describeGroup={() => ''}
            onRows={() => undefined}
            onRemove={() => undefined}
            onSelectModel={() => undefined}
        />,
    );
    const models = server.llm ? server.indices.map((index) => drawModel(rows[index], { status: rows[index].id ? statuses.get(rows[index].id!) : undefined })).join('') : '';
    return pane + models;
};
const render = (row: BackendRow, status?: RowStatus) => renderRows([row], status);

const status = (patch: Partial<RowStatus>): RowStatus => ({
    id: 'a', service: 'ollama', reach: 'this_machine', liveness: 'up', latency_ms: null, error: null, busy: null, loaded: true, ...patch,
});

describe('the fields of each kind', () => {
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
        expect(render({ service: 'openai', url: 'https://api.openai.com/v1', group: 'cloud', model: 'g', id: 'c' })).toContain('rowEditor.apiKey.hintOpenAiPublic');
        expect(render({ service: 'openai', url: 'http://192.168.1.20:8080/v1', group: 'gpu1', model: 'g', id: 'c' })).toContain('rowEditor.apiKey.hintOpenAiLocal');
        expect(render({ service: 'anthropic', url: 'https://api.anthropic.com', group: 'cloud', model: 'c', id: 'a' })).toContain('rowEditor.apiKey.hintAnthropic');
        const configured = render({ service: 'whisper', url: 'http://10.0.0.5:28090/whisper', group: 'remote1', id: 'w', api_key: '' });
        expect(configured).toContain('rowEditor.apiKey.configured');
    });

    // embedding-not-resident-2026-11-15.md: a row of the embedding service has its key field
    // (a hosted API's row needs one), with a hint that one at an address of ours drops it.
    it('says that the embedding service takes no key at an address of ours', () => {
        const html = render({ service: 'embedding', url: 'http://127.0.0.1:6900', group: 'gpu1', id: 'e' });
        expect(html).toContain('rowEditor.fields.apiKey');
        expect(html).toContain('rowEditor.apiKey.hintEmbedding');
        expect(html).not.toContain('rowEditor.apiKey.hintXApiKey');
        expect(render({ service: 'whisper', url: 'http://127.0.0.1:8604', group: 'gpu1', id: 'w' })).not.toContain('rowEditor.apiKey.hintEmbedding');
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

    // new-backends-2026-11-15.md: the three engines of another machine. Their key travels as
    // X-API-Key and is never shown again once saved; their URL is a private address; the
    // video row's longest clip has its own default.
    it('draws the engines of their own API with their key, their private URL and their limits', () => {
        const rows: BackendRow[] = [
            { service: 'tts-wrapper', url: 'http://10.0.0.5:50031', group: 'remote1', id: 't', api_key: '' },
            { service: 'triposr', url: 'http://10.0.0.5:8000', group: 'remote1', id: 'r', api_key: '' },
            { service: 'hyperflow', url: 'http://10.0.0.5:7861', group: 'remote1', id: 'h', api_key: '' },
        ];
        for (const row of rows) {
            const html = render(row);
            expect(html).toContain('rowEditor.apiKey.hintXApiKey');
            expect(html).toContain('rowEditor.apiKey.configured');
            expect(html).toContain('type="password"');
            expect(html).toContain('rowEditor.url.hintPrivate');
            expect(html).toContain('rowEditor.fields.licenseNote');
            expect(html).not.toContain('rowEditor.fields.maxParallel');
            expect(html).not.toContain('rowEditor.fields.routerMode');
        }
        const video = render(rows[2]);
        expect(video).toContain('rowEditor.limits.maxDurationVideo');
        expect(video).toContain('placeholder="6"');
        expect(render(rows[1])).not.toContain('rowEditor.fields.maxDuration');
        expect(render({ service: 'music-gen', url: 'http://10.0.0.5:9000', group: 'remote1', id: 'm' })).toContain('placeholder="120"');
        expect(render({ service: 'whisper', url: 'http://127.0.0.1:8604', group: 'gpu1', id: 'w' })).not.toContain('rowEditor.url.hintPrivate');
    });

    // The llama-server in router mode is the admin's word on an openai row, and on no other.
    it('offers router mode on an openai row alone', () => {
        const openai: BackendRow = { service: 'openai', url: 'http://127.0.0.1:8080/v1', group: 'gpu1', model: 'q', id: 'o' };
        expect(render(openai)).toContain('rowEditor.fields.routerMode');
        expect(render({ ...openai, router_mode: true })).toContain('rowEditor.routerMode.on');
        for (const service of ['ollama', 'anthropic', 'whisper', 'hyperflow']) {
            expect(render({ ...openai, service, id: service })).not.toContain('rowEditor.fields.routerMode');
        }
    });
});

// The unload button is drawn on a row the router can let a model go from, and works once the router holds the row as drawn.
describe('ModelPane', () => {
    const row: BackendRow = { service: 'openai', url: 'http://192.168.1.20:8080/v1', group: 'remote1', id: 'm', model: 'qwen3-8b', router_mode: true };
    const draw = (patch: Partial<BackendRow>, props: { unloadWay: boolean; unloadReady: boolean }, status?: RowStatus) => drawModel({ ...row, ...patch }, { ...props, status });

    it('draws the unload button where there is a way, enabled only when the router holds the row', () => {
        expect(draw({}, { unloadWay: false, unloadReady: false })).not.toContain('admin.servers.unload.button');
        const waiting = draw({}, { unloadWay: true, unloadReady: false });
        expect(waiting).toContain('admin.servers.unload.button');
        expect(waiting).toMatch(/<button[^>]*disabled=""[^>]*>(?:(?!<\/button>).)*admin\.servers\.unload\.button/);
        expect(draw({}, { unloadWay: true, unloadReady: true })).not.toMatch(/<button[^>]*disabled=""[^>]*>(?:(?!<\/button>).)*admin\.servers\.unload\.button/);
    });

    it('says a model is in use and loaded from the row\'s own state, and a new row has none yet', () => {
        const html = draw({}, { unloadWay: true, unloadReady: true }, status({ id: 'm', service: 'openai', busy: true, loaded: true }));
        expect(html).toContain('admin.servers.model.inUse');
        expect(html).toContain('rowEditor.status.loaded');
        expect(draw({}, { unloadWay: true, unloadReady: false })).toContain('admin.servers.model.unsaved');
    });

    it('has the row\'s name in the API, which can be changed once the draft is saved (readable-row-ids-2026-11-24.md)', () => {
        const onRename = async () => undefined;
        expect(drawModel(row)).not.toContain('admin.apiName.title');
        const html = drawModel(row, { rename: { bundled: false, unsaved: false, onRename } });
        expect(html).toContain('admin.apiName.title');
        expect(html).toContain('value="m"');
        expect(html).toContain('admin.apiName.hint');
        expect(drawModel(row, { rename: { bundled: true, unsaved: false, onRename } })).toContain('admin.apiName.hintBundled');
        const waiting = drawModel(row, { rename: { bundled: false, unsaved: true, onRename } });
        expect(waiting).toContain('admin.apiName.saveFirst');
        expect(waiting).toMatch(/<button[^>]*disabled=""[^>]*>(?:(?!<\/button>).)*admin\.apiName\.rename/);
    });

    it('says the latest failure, none, or that it is not known', () => {
        expect(drawModel(row)).toContain('admin.models.failureUnknown');
        expect(drawModel(row, { failuresKnown: true })).toContain('admin.models.failureNone');
        expect(drawModel(row, { failuresKnown: true, now: 120_000, failure: { at: 0, token_name: null, route: '/v1/chat/completions', row_id: 'm', model: null, status: 502, took_ms: 1, waited_ms: null, error: { code: 'upstream_error', message: 'x' } } })).toContain('admin.models.failureAt');
    });

    // model-checks-2026-11-25.md: the model is tried by calling it, and what was found is kept and shown.
    const checked: Checked = {
        thinking: { support: 'toggle', wire: 'reasoning_effort', in_content: false, checked_at: 0, tries: [
            { wire: 'reasoning_effort', on: 'thought', off: 'plain' },
            { wire: 'chat_template_kwargs', on: 'thought', off: 'thought' },
            { wire: 'chat_template_effort', on: 'refused', off: 'refused', detail: 'HTTP 400' },
        ] },
        images: { supported: true, answer: 'Red.', checked_at: 0 },
        context: { tokens: 16384, checked_at: 0 },
        effort: { wire: 'reasoning_effort', levels: ['minimal', 'low', 'high'], checked_at: 0, tries: [
            { level: 'minimal', taken: true, thinking: 250 }, { level: 'low', taken: true, thinking: 1000 }, { level: 'high', taken: true, thinking: 1500 }, { level: 'xhigh', taken: false, thinking: 0 },
        ] },
    };

    it('draws one auto press, held back until the row is saved as drawn, and none without the API', () => {
        const api = {} as AdminApi;
        expect(drawModel(row)).not.toContain('rowEditor.auto.button');
        const waiting = drawModel(row, { api });
        expect(waiting.match(/rowEditor\.auto\.button/g)).toHaveLength(1);
        expect(waiting).toMatch(/<button[^>]*disabled=""[^>]*>(?:(?!<\/button>).)*rowEditor\.auto\.button/);
        expect(waiting).toContain('rowEditor.auto.saveFirst');
        expect(waiting).toContain('rowEditor.auto.never');
        const ready = drawModel(row, { api, checkReady: true });
        expect(ready).not.toMatch(/<button[^>]*disabled=""[^>]*>(?:(?!<\/button>).)*rowEditor\.auto\.button/);
        expect(ready).toContain('rowEditor.auto.lead');
    });

    it('is green and fetched while the fields hold what was found, and changed once one is set by hand', () => {
        const api = {} as AdminApi;
        const fetched = status({ id: 'm', service: 'openai', checked });
        // Written as found: fetched.
        const written = drawModel({ ...row, thinking: 'toggle', thinking_wire: 'reasoning_effort', thinking_levels: ['minimal', 'low', 'high'], images: true, context_length: 16384 }, { api, checkReady: true, status: fetched });
        expect(written).toContain('rowEditor.auto.fetchedAt');
        expect(written).toMatch(/aria-pressed="true"[^>]*>(?:(?!<\/button>).)*rowEditor\.auto\.fetched/);
        expect(written).toContain('rowEditor.source.fetched');
        expect(written).not.toContain('rowEditor.source.admin');
        // Left empty, the fields read what was found: fetched too.
        expect(drawModel(row, { api, checkReady: true, status: fetched })).toContain('rowEditor.auto.fetchedAt');
        // One field set by hand to another value: changed, and that field is the admin's.
        const changed = drawModel({ ...row, images: false }, { api, checkReady: true, status: fetched });
        expect(changed).toContain('rowEditor.auto.changed');
        expect(changed).toContain('rowEditor.source.admin');
        expect(changed).not.toMatch(/aria-pressed="true"/);
        // The details are folded away, each way and each depth there.
        expect(written).toContain('rowEditor.auto.details');
        expect(written).toContain('rowEditor.auto.thinking.reply.refused');
        expect(written).toContain('rowEditor.auto.effort.amount');
        expect(written).not.toContain('rowEditor.auto.thinking.inContent');
        const tags = status({ id: 'm', service: 'openai', checked: { ...checked, thinking: { ...checked.thinking!, in_content: true } } });
        expect(drawModel(row, { api, status: tags })).toContain('rowEditor.auto.thinking.inContent');
        const capped = status({ id: 'm', service: 'openai', checked: { ...checked, effort: { ...checked.effort!, levels: [], capped: true } } });
        expect(drawModel(row, { api, status: capped })).toContain('rowEditor.auto.effort.capped');
    });

    // sskrc/ai-router#20: a server that lists the depths it takes offers them where nothing else does, each alias named.
    it('offers the depths the server lists, and names the ones it reads as another', () => {
        const listed = status({ id: 'm', service: 'openai', server: { context_length: null, images: null, thinking: 'toggle', tools: null, thinking_levels: ['low', 'medium', 'xhigh'], thinking_aliases: { high: 'xhigh', minimal: 'low' } } });
        const html = drawModel({ ...row, thinking_wire: 'reasoning_effort' }, { status: listed });
        expect(html).toMatch(/<input type="checkbox" checked=""[^>]*\/><span>xhigh<\/span>/);
        expect(html).not.toMatch(/<input type="checkbox" checked=""[^>]*\/><span>high<\/span>/);
        expect(html).toContain('rowEditor.thinkingLevels.readAs');
    });

    it('fills the fields left empty with what was found, before what the server says', () => {
        const said = status({ id: 'm', service: 'openai', checked, server: { context_length: 8192, images: false, thinking: 'none', tools: null } });
        const html = drawModel(row, { status: said });
        expect(html).toContain('value="16384"');
        expect(html).toMatch(/<input type="checkbox" checked=""[^>]*\/><span>minimal<\/span>/);
        expect(html).not.toMatch(/<input type="checkbox" checked=""[^>]*\/><span>medium<\/span>/);
    });

    // R1 added three ways of sending how deeply a model thinks; each is chosen from the model's own fields and explained there.
    it('explains the way of sending thinking that the row has chosen, and offers the depth where the way carries one', () => {
        const open = (patch: Partial<BackendRow>) => drawModel({ ...row, thinking: 'toggle', ...patch }, { unloadWay: true, unloadReady: true });
        expect(open({})).toContain('rowEditor.thinkingWire.hint.openai');
        for (const wire of ['chat_template_effort', 'reasoning_budget'] as const) {
            const html = open({ thinking_wire: wire });
            expect(html).toContain(`rowEditor.thinkingWire.${wire}`);
            expect(html).toContain('rowEditor.fields.thinkingLevel');
        }
        expect(open({ thinking_wire: 'chat_template_kwargs' })).not.toContain('rowEditor.fields.thinkingLevel"');
        const anthropic = drawModel({ service: 'anthropic', url: 'https://api.anthropic.com', group: 'cloud', id: 'a', model: 'c', thinking: 'toggle', thinking_wire: 'budget_tokens' });
        expect(anthropic).toContain('rowEditor.thinkingWire.budget_tokens');
    });
});

// A server's pane: its state is of the address, a chat server lists its models, any other kind is a leaf with its own fields.
describe('what the server said, in the model fields', () => {
    // model-facts-from-backend-2026-11-22.md: an empty field shows the server's value, marked as the server's; a
    // field the admin wrote wins and offers the way back; tools are the server's alone.
    const row: BackendRow = { service: 'openai', url: 'http://127.0.0.1:8080/v1', group: 'gpu1', model: 'gemma4-12b', id: 'a' };
    const said = status({ service: 'openai', server: { context_length: 32768, images: true, thinking: 'toggle', tools: true } });

    it('shows the server\'s window as the field\'s value and marks it the server\'s', () => {
        const drawn = drawModel(row, { status: said });
        expect(drawn).toContain('value="32768"');
        expect(drawn).toContain('rowEditor.source.server');
        expect(drawn).not.toContain('rowEditor.source.admin');
        expect(drawn).toContain('rowEditor.source.serverValue');
        expect(drawn).toContain('rowEditor.fields.tools');
    });

    it('keeps what the admin wrote, says the server\'s beside it, and offers the way back', () => {
        const drawn = drawModel({ ...row, context_length: 8192, images: false, thinking: 'none' }, { status: said });
        expect(drawn).toContain('value="8192"');
        expect(drawn).toContain('rowEditor.source.admin');
        expect(drawn).toContain('rowEditor.source.serverSays');
        expect(drawn.split('rowEditor.source.reset').length - 1).toBe(3);
    });

    it('says nothing of a source the round has not heard', () => {
        const drawn = drawModel(row, { status: status({ service: 'openai', server: null }) });
        expect(drawn).not.toContain('rowEditor.source.server');
        expect(drawn).not.toContain('rowEditor.fields.tools');
        expect(drawn).toContain('placeholder="rowEditor.contextLength.unknown"');
    });
});

describe('ServerPane', () => {
    const models: BackendRow[] = [
        { service: 'openai', url: 'http://192.168.1.20:8080/v1', group: 'remote1', id: 'a', model: 'qwen3-8b', router_mode: true },
        { service: 'openai', url: 'http://192.168.1.20:8080/v1', group: 'remote1', id: 'b', model: 'gemma-4', router_mode: true },
    ];
    const pane = (rows: BackendRow[], status?: RowStatus, saved: BackendRow[] = rows, keyNeeded = false) => renderToStaticMarkup(
        <ServerPane api={{} as AdminApi} server={serversOf(rows)[0]} rows={rows} saved={saved} taken={[]} statuses={new Map(status ? [[status.id, status]] : [])} disabled={false}
            keyNeeded={keyNeeded} groups={[]} describeGroup={() => ''} onRows={() => undefined} onRemove={() => undefined} onSelectModel={() => undefined} />,
    );

    it('lists the models of a chat server and has the server\'s common fields once', () => {
        const html = pane(models, status({ id: 'a', service: 'openai', reach: 'other_node', latency_ms: 40, loaded: true }));
        expect(html).toContain('admin.servers.models.fetchAgain');
        expect(html).toContain('qwen3-8b');
        expect(html).toContain('gemma-4');
        expect(html.match(/id="server-a-url"/g)).toHaveLength(1);
        expect(html.match(/rowEditor\.fields\.routerMode/g)).toHaveLength(1);
        expect(html).not.toContain('rowEditor.fields.temperature');
        expect(html).toContain('40 ms');
        expect(html).toContain('admin.kinds.places.other_node.label');
    });

    it('draws a server of any other kind with no model list', () => {
        const html = pane([{ service: 'whisper', url: 'http://127.0.0.1:8604', group: 'gpu1', id: 'w' }]);
        expect(html).not.toContain('admin.servers.models.fetchAgain');
        expect(html).not.toContain('admin.servers.models.title');
    });

    it('says the key has to be typed again when the router would not keep it', () => {
        const html = pane(models.map((row) => ({ ...row, api_key: '' })), undefined, [], true);
        expect(html).toContain('admin.servers.keyNeeded');
        expect(html).toContain('admin.servers.keyNeededPlaceholder');
    });
});
