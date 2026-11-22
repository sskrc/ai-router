import { describe, expect, it } from 'vitest'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import type { ActivityEntry, RowStatus } from '../../api/types'
import { bundleTreeOf, lastFailures, locate, renameGroup, stateOf, treeOf } from './modelTree'

const row = (patch: Partial<AiEndpoint>): AiEndpoint => ({ service: 'ollama', url: 'http://127.0.0.1:11434', group: 'gpu1', id: 'a', model: 'gemma4', ...patch })
const status = (patch: Partial<RowStatus>): RowStatus => ({ id: 'a', service: 'ollama', reach: 'this_machine', liveness: 'up', latency_ms: 3, error: null, busy: null, loaded: null, ...patch })
const call = (patch: Partial<ActivityEntry>): ActivityEntry => ({ at: 1, token_name: null, route: '/v1/x', row_id: 'a', model: null, status: 200, took_ms: 1, waited_ms: null, error: null, ...patch })
const byId = (list: RowStatus[]) => new Map(list.map((one) => [one.id, one] as const))

describe('the models tree', () => {
  const table: AiEndpoint[] = [
    row({ id: 'a', model: 'gemma4' }),
    row({ id: 'w', service: 'whisper', url: 'http://127.0.0.1:8604', model: undefined }),
    row({ id: 'b', model: 'qwen3', label: 'Qwen 3' }),
    row({ id: 'c', service: 'openai', url: 'http://192.168.1.20:8080/v1', group: 'remote1', model: 'strata' }),
  ]

  it('files servers under their GPU group and models under their server, in the table\'s order', () => {
    const tree = treeOf(table, byId([status({ loaded: true }), status({ id: 'w', service: 'whisper', liveness: 'down' })]), (service) => service)
    expect(tree.map((group) => group.name)).toEqual(['gpu1', 'remote1'])
    expect(tree[0].servers.map((server) => [server.service, server.host, server.state])).toEqual([['ollama', '127.0.0.1:11434', 'standby'], ['whisper', '127.0.0.1:8604', 'down']])
    expect(tree[0].servers[0].models.map((model) => [model.id, model.name, model.index, model.state])).toEqual([['a', 'gemma4', 0, 'loaded'], ['b', 'Qwen 3', 2, 'unknown']])
  })

  it('makes a server of a kind with no model list a leaf', () => {
    const tree = treeOf(table, new Map(), (service) => service)
    expect(tree[0].servers[1].models).toEqual([])
    expect(tree[0].servers[1].server.llm).toBe(false)
  })

  it('puts a server whose rows sit in two groups under both, each with its own rows, and indices into the whole table', () => {
    const split = [row({ id: 'a' }), row({ id: 'x', service: 'whisper', url: 'http://127.0.0.1:8604', model: undefined }), row({ id: 'b', model: 'qwen3', group: 'gpu2' })]
    const tree = treeOf(split, new Map(), (service) => service)
    expect(tree.map((group) => [group.name, group.servers.map((server) => server.models.map((model) => model.index))])).toEqual([['gpu1', [[0], []]], ['gpu2', [[2]]]])
    expect(tree[1].servers[0].server.indices).toEqual([0, 2])
    expect(tree[0].servers[0].node).not.toBe(tree[1].servers[0].node)
  })

  it('finds what a selection names, and nothing once it is gone', () => {
    const tree = treeOf(table, new Map(), (service) => service)
    expect(locate(tree, { kind: 'model', id: 'b' })?.server?.service).toBe('ollama')
    expect(locate(tree, { kind: 'server', group: 'remote1', server: 'c' })?.group?.name).toBe('remote1')
    expect(locate(tree, { kind: 'server', group: 'gpu1', server: 'c' })).toBeUndefined()
    expect(locate(tree, { kind: 'group', group: 'gpu1' })?.group?.servers).toHaveLength(2)
    expect(locate(tree, { kind: 'model', id: 'gone' })).toBeUndefined()
  })

  it('renames a group by moving every row in it', () => {
    expect(renameGroup(table, 'gpu1', 'v100').map((one) => one.group)).toEqual(['v100', 'v100', 'v100', 'remote1'])
  })

  it('says a row\'s state: loaded, answering, not answering, not known', () => {
    expect(stateOf(status({ loaded: true }))).toBe('loaded')
    expect(stateOf(status({ loaded: false }))).toBe('standby')
    expect(stateOf(status({ loaded: null }))).toBe('standby')
    expect(stateOf(status({ liveness: 'down' }))).toBe('down')
    expect(stateOf(status({ liveness: 'unknown' }))).toBe('unknown')
    expect(stateOf(undefined)).toBe('unknown')
  })

  it('takes the latest failure of each row, and a call that went well is none', () => {
    const found = lastFailures([call({ at: 9 }), call({ at: 8, status: 502, error: { code: 'upstream_error', message: 'm' } }), call({ at: 7, status: 500 }), call({ row_id: null, status: 500 })])
    expect([...found.keys()]).toEqual(['a'])
    expect(found.get('a')?.at).toBe(8)
  })
})

describe('the bundles in the tree', () => {
  it('draws each bundle by its label, with the models it sends to, the one that is gone marked and not picked', () => {
    const rows = [
      row({ id: 'p40', model: 'gemma4-12b', url: 'http://10.0.0.1:8080/v1', service: 'openai' }),
      row({ id: 'v100', model: 'gemma4-12b', url: 'http://10.0.0.2:8080/v1', service: 'openai', label: 'Gemma 12B' }),
    ]
    const tree = bundleTreeOf([{ id: 'gemma-any', label: 'Gemma (どれでも)', members: ['p40', 'v100', 'gone'] }, { id: 'plain', label: null, members: ['p40'] }], rows, byId([status({ id: 'p40', loaded: true })]), (service) => service)
    expect(tree.map((bundle) => bundle.name)).toEqual(['Gemma (どれでも)', 'plain'])
    expect(tree[0].members).toEqual([
      { id: 'p40', name: 'gemma4-12b', host: '10.0.0.1:8080', state: 'loaded', missing: false },
      { id: 'v100', name: 'Gemma 12B', host: '10.0.0.2:8080', state: 'unknown', missing: false },
      { id: 'gone', name: 'gone', host: '', state: 'unknown', missing: true },
    ])
  })
})
