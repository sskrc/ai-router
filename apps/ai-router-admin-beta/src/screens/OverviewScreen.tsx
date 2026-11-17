import { Activity, AlertTriangle, CheckCircle2, Cpu, Gauge, KeyRound, Layers, Network, Plus, Zap } from 'lucide-react'
import { formatBytes, serviceMetaOf } from '../catalog'
import type { Lang } from '../session'
import type { ArbiterAnswer, EndpointsAnswer, TokensAnswer } from '../types'

export type NavTab = 'overview' | 'engines' | 'bundles' | 'tokens' | 'benchmarks' | 'docs'

interface Props {
  lang: Lang
  endpoints: EndpointsAnswer | null
  arbiter: ArbiterAnswer | null
  tokens: TokensAnswer | null
  loading: boolean
  onNavigate: (tab: NavTab) => void
}

export const OverviewScreen: React.FC<Props> = ({ lang, endpoints, arbiter, tokens, loading, onNavigate }) => {
  const ja = lang === 'ja'
  const rows = endpoints?.rows ?? []
  const statuses = endpoints?.status ?? []
  const statusMap = new Map(statuses.map((s) => [s.id, s]))

  const upCount = statuses.filter((s) => s.liveness === 'up').length
  const downCount = statuses.filter((s) => s.liveness === 'down').length
  const gpuGroups = arbiter?.gpu ?? []
  const loadedModels = gpuGroups.reduce((acc, g) => acc + g.models.length, 0)
  const inFlight = (arbiter?.windows ?? []).reduce((acc, w) => acc + w.in_flight, 0)
  const pending = (arbiter?.demands ?? []).reduce((acc, d) => acc + d.pending, 0)
  const activeTokens = (tokens?.tokens ?? []).filter((t) => t.revoked_at == null).length

  const downRows = rows.filter((r) => statusMap.get(r.id ?? '')?.liveness === 'down')

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 20 }}>
      {/* KPI Row */}
      <div className="grid-4">
        <div className="kpi-card">
          <div className="kpi-label">
            <span>{ja ? 'AI エンジン稼働' : 'Engines Online'}</span>
            <Network size={15} />
          </div>
          <div className="kpi-value">
            {loading && !endpoints ? '—' : `${upCount} / ${rows.length}`}
          </div>
          <div className="kpi-hint">
            {downCount > 0 ? (
              <span className="pill pill-danger">
                <span className="dot" />
                {ja ? `${downCount} 件が応答なし` : `${downCount} down`}
              </span>
            ) : rows.length > 0 ? (
              <span className="pill pill-ok">
                <span className="dot" />
                {ja ? 'すべて正常' : 'All healthy'}
              </span>
            ) : (
              <span>{ja ? '未登録' : 'None registered'}</span>
            )}
          </div>
        </div>

        <div className="kpi-card">
          <div className="kpi-label">
            <span>{ja ? 'GPU・ロード中モデル' : 'GPUs & Loaded Models'}</span>
            <Cpu size={15} />
          </div>
          <div className="kpi-value">{gpuGroups.length}</div>
          <div className="kpi-hint">
            {ja ? `現在 ${loadedModels} モデルがメモリ常駐中` : `${loadedModels} models loaded`}
          </div>
        </div>

        <div className="kpi-card">
          <div className="kpi-label">
            <span>{ja ? '処理中 / 待機中のリクエスト' : 'Active / Queued'}</span>
            <Activity size={15} />
          </div>
          <div className="kpi-value">
            {inFlight} / {pending}
          </div>
          <div className="kpi-hint">
            {pending > 0
              ? ja
                ? '順番待ちが発生しています'
                : 'Requests waiting for GPU turn'
              : ja
                ? '混雑なし'
                : 'No backlog'}
          </div>
        </div>

        <div className="kpi-card">
          <div className="kpi-label">
            <span>{ja ? '有効な API トークン' : 'Active Tokens'}</span>
            <KeyRound size={15} />
          </div>
          <div className="kpi-value">{tokens ? activeTokens : '—'}</div>
          <div className="kpi-hint">
            {ja ? 'アプリからの接続用キー' : 'Keys issued to applications'}
          </div>
        </div>
      </div>

      {/* Alert for down rows */}
      {downRows.length > 0 && (
        <div className="banner banner-danger">
          <AlertTriangle size={18} style={{ flexShrink: 0, marginTop: 1 }} />
          <div style={{ flex: 1 }}>
            <div style={{ fontWeight: 600 }}>
              {ja
                ? `${downRows.length} 個のエンジンに接続できません`
                : `${downRows.length} engine(s) unreachable`}
            </div>
            <div style={{ fontSize: 12.5, marginTop: 4, display: 'flex', flexWrap: 'wrap', gap: 8 }}>
              {downRows.map((row) => {
                const st = statusMap.get(row.id ?? '')
                return (
                  <span key={row.id ?? row.url} className="pill pill-danger">
                    {row.id ?? row.url}: {st?.error ?? 'down'}
                  </span>
                )
              })}
            </div>
          </div>
          <button type="button" className="btn btn-sm" onClick={() => onNavigate('engines')}>
            {ja ? 'エンジンを確認' : 'Inspect'}
          </button>
        </div>
      )}

      {/* Setup Flow Guide & Quick Actions */}
      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">{ja ? 'AI-Router の基本フロー' : 'How AI-Router Works'}</h2>
            <p className="card-desc">
              {ja
                ? '初めての方は、以下の 3 ステップでアプリから AI を使えるようになります。'
                : 'Follow these 3 steps to connect your apps to AI engines.'}
            </p>
          </div>
          <button type="button" className="btn btn-sm" onClick={() => onNavigate('benchmarks')}>
            <Gauge size={14} />
            <span>{ja ? '速度を計測' : 'Run Benchmark'}</span>
          </button>
        </div>
        <div className="grid-3">
          <div style={{ padding: 14, borderRadius: 10, background: 'var(--bg-subtle)', display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontWeight: 600 }}>
              <span className="pill pill-primary">Step 1</span>
              <span>{ja ? 'AI エンジンを登録' : 'Register AI Engines'}</span>
            </div>
            <div style={{ fontSize: 12.5, color: 'var(--text-muted)', flex: 1 }}>
              {ja
                ? 'Ollama・画像生成・動画生成・音声などの接続先 URL を登録します。'
                : 'Add URLs for Ollama, image/video generators, speech, etc.'}
            </div>
            <button type="button" className="btn btn-sm btn-primary" onClick={() => onNavigate('engines')}>
              <Plus size={14} />
              <span>{ja ? 'エンジン管理へ' : 'Manage Engines'}</span>
            </button>
          </div>

          <div style={{ padding: 14, borderRadius: 10, background: 'var(--bg-subtle)', display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontWeight: 600 }}>
              <span className="pill pill-primary">Step 2</span>
              <span>{ja ? 'モデルを束ねる（任意）' : 'Create Bundles (Optional)'}</span>
            </div>
            <div style={{ fontSize: 12.5, color: 'var(--text-muted)', flex: 1 }}>
              {ja
                ? '用途別の仮想モデル名（例: fast-chat）に複数エンジンをまとめられます。'
                : 'Group multiple engines under one virtual model name.'}
            </div>
            <button type="button" className="btn btn-sm" onClick={() => onNavigate('bundles')}>
              <Layers size={14} />
              <span>{ja ? 'バンドル管理へ' : 'Manage Bundles'}</span>
            </button>
          </div>

          <div style={{ padding: 14, borderRadius: 10, background: 'var(--bg-subtle)', display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontWeight: 600 }}>
              <span className="pill pill-primary">Step 3</span>
              <span>{ja ? 'API トークンを発行' : 'Issue API Tokens'}</span>
            </div>
            <div style={{ fontSize: 12.5, color: 'var(--text-muted)', flex: 1 }}>
              {ja
                ? 'アプリごとに使える機能や優先度を決めて API キーを発行します。'
                : 'Issue scoped API keys with service permissions & rate limits.'}
            </div>
            <button type="button" className="btn btn-sm" onClick={() => onNavigate('tokens')}>
              <KeyRound size={14} />
              <span>{ja ? 'トークン管理へ' : 'Manage Tokens'}</span>
            </button>
          </div>
        </div>
      </div>

      {/* GPU Groups & Live Engines */}
      <div className="grid-2">
        <div className="card">
          <div className="card-header">
            <div>
              <h2 className="card-title">{ja ? 'GPU メモリと常駐モデル' : 'GPU Memory & Loaded Models'}</h2>
              <p className="card-desc">
                {ja ? 'グループごとの VRAM 予算と現在ロード中のモデル' : 'VRAM budget and resident models per GPU group'}
              </p>
            </div>
          </div>
          {gpuGroups.length === 0 ? (
            <div style={{ color: 'var(--text-faint)', fontSize: 13 }}>
              {ja ? 'GPU グループはまだありません。' : 'No GPU groups active.'}
            </div>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              {gpuGroups.map((gpu) => {
                const usedBytes = gpu.models.reduce((acc, m) => acc + (m.size ?? 0), 0)
                const pct = gpu.budget && gpu.budget > 0 ? Math.min(100, Math.round((usedBytes / gpu.budget) * 100)) : 0
                return (
                  <div key={gpu.group} style={{ padding: 12, borderRadius: 10, border: '1px solid var(--border)' }}>
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 6 }}>
                      <span className="mono" style={{ fontWeight: 600 }}>{gpu.group}</span>
                      <span style={{ fontSize: 12, color: 'var(--text-muted)' }}>
                        {gpu.budget ? `${formatBytes(usedBytes)} / ${formatBytes(gpu.budget)} (${pct}%)` : formatBytes(usedBytes)}
                      </span>
                    </div>
                    {gpu.budget && gpu.budget > 0 && (
                      <div className="progress-track" style={{ marginBottom: 8 }}>
                        <div className="progress-fill" style={{ width: `${pct}%` }} />
                      </div>
                    )}
                    <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
                      {gpu.models.length === 0 ? (
                        <span style={{ fontSize: 12, color: 'var(--text-faint)' }}>
                          {ja ? '常駐モデルなし（空き）' : 'Idle (no models loaded)'}
                        </span>
                      ) : (
                        gpu.models.map((m) => (
                          <span key={`${m.service}:${m.model}`} className="pill pill-primary">
                            <Zap size={11} />
                            {m.service}: {m.model} {m.size != null ? `(${formatBytes(m.size)})` : ''}
                          </span>
                        ))
                      )}
                    </div>
                  </div>
                )
              })}
            </div>
          )}
        </div>

        <div className="card">
          <div className="card-header">
            <div>
              <h2 className="card-title">{ja ? '登録済みエンジンの状態' : 'Registered Engines'}</h2>
              <p className="card-desc">
                {ja ? '直近のヘルスチェック結果' : 'Latest liveness check results'}
              </p>
            </div>
            <button type="button" className="btn btn-sm" onClick={() => onNavigate('engines')}>
              {ja ? 'すべて見る' : 'View all'}
            </button>
          </div>
          {rows.length === 0 ? (
            <div style={{ color: 'var(--text-faint)', fontSize: 13 }}>
              {ja ? 'エンジンが登録されていません。' : 'No engines registered yet.'}
            </div>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8, maxHeight: 340, overflowY: 'auto' }}>
              {rows.map((row) => {
                const st = statusMap.get(row.id ?? '')
                const meta = serviceMetaOf(row.service)
                const liveness = st?.liveness ?? 'unknown'
                return (
                  <div
                    key={row.id}
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 10,
                      padding: '8px 10px',
                      borderRadius: 8,
                      border: '1px solid var(--border)',
                    }}
                  >
                    <div style={{ minWidth: 0 }}>
                      <div style={{ fontWeight: 600, fontSize: 13, display: 'flex', alignItems: 'center', gap: 6 }}>
                        <span>{row.id}</span>
                        <span className="pill">{ja ? meta.labelJa : meta.labelEn}</span>
                      </div>
                      <div className="mono" style={{ fontSize: 11.5, color: 'var(--text-faint)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                        {row.model ? `${row.model} · ` : ''}{row.url}
                      </div>
                    </div>
                    <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexShrink: 0 }}>
                      {st?.loaded && (
                        <span className="pill pill-primary">{ja ? 'ロード済' : 'Loaded'}</span>
                      )}
                      {liveness === 'up' ? (
                        <span className="pill pill-ok">
                          <CheckCircle2 size={11} />
                          {st?.latency_ms != null ? `${st.latency_ms}ms` : 'UP'}
                        </span>
                      ) : liveness === 'down' ? (
                        <span className="pill pill-danger">
                          <span className="dot" />
                          DOWN
                        </span>
                      ) : (
                        <span className="pill">UNKNOWN</span>
                      )}
                    </div>
                  </div>
                )
              })}
            </div>
          )}
        </div>
      </div>
    </div>
  )
}
