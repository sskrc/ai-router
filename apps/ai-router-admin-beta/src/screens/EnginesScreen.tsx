import { useMemo, useState } from 'react'
import { CheckCircle2, DownloadCloud, Edit3, Plus, PowerOff, Search, Trash2, X } from 'lucide-react'
import { AdminApiError, type AdminApi } from '../api'
import { CATEGORIES, SERVICE_CATALOG, serviceMetaOf, type CategoryId } from '../catalog'
import type { Lang } from '../session'
import type { AiEndpoint, AiServiceName, EndpointsAnswer } from '../types'

interface Props {
  lang: Lang
  api: AdminApi
  data: EndpointsAnswer | null
  onChanged: () => void
}

const emptyDraft = (service: AiServiceName = 'ollama'): AiEndpoint => {
  const meta = serviceMetaOf(service)
  return {
    id: `${service}-1`,
    service,
    url: meta.defaultUrl,
    group: 'local',
    model: '',
  } as AiEndpoint
}

export const EnginesScreen: React.FC<Props> = ({ lang, api, data, onChanged }) => {
  const ja = lang === 'ja'
  const [category, setCategory] = useState<'all' | CategoryId>('all')
  const [query, setQuery] = useState('')
  const [editingIndex, setEditingIndex] = useState<number | 'new' | null>(null)
  const [draft, setDraft] = useState<AiEndpoint>(() => emptyDraft())
  const [showAdvanced, setShowAdvanced] = useState(false)
  const [saving, setSaving] = useState(false)
  const [unloadingId, setUnloadingId] = useState<string | null>(null)
  const [discovering, setDiscovering] = useState(false)
  const [discoveredModels, setDiscoveredModels] = useState<{ id: string; loaded?: boolean | null }[]>([])
  const [feedback, setFeedback] = useState<{ kind: 'ok' | 'danger'; text: string } | null>(null)

  const rows = data?.rows ?? []
  const statusMap = useMemo(() => new Map((data?.status ?? []).map((s) => [s.id, s])), [data?.status])

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase()
    return rows
      .map((row, index) => ({ row, index, meta: serviceMetaOf(row.service) }))
      .filter(({ row, meta }) => {
        if (category !== 'all' && meta.category !== category) return false
        if (!q) return true
        return (
          (row.id ?? '').toLowerCase().includes(q) ||
          row.service.toLowerCase().includes(q) ||
          row.url.toLowerCase().includes(q) ||
          (row.model ?? '').toLowerCase().includes(q) ||
          (row.group ?? '').toLowerCase().includes(q)
        )
      })
  }, [rows, category, query])

  const openNew = () => {
    setDraft(emptyDraft('ollama'))
    setEditingIndex('new')
    setShowAdvanced(false)
    setDiscoveredModels([])
    setFeedback(null)
  }

  const openEdit = (row: AiEndpoint, index: number) => {
    setDraft({ ...row })
    setEditingIndex(index)
    setShowAdvanced(false)
    setDiscoveredModels([])
    setFeedback(null)
  }

  const closeDrawer = () => {
    setEditingIndex(null)
    setDiscoveredModels([])
  }

  const saveDraft = async () => {
    setSaving(true)
    setFeedback(null)
    try {
      const cleaned = { ...draft } as Record<string, unknown>
      if (!cleaned.model) delete cleaned.model
      if (!cleaned.api_key) delete cleaned.api_key
      if (!cleaned.group) delete cleaned.group
      const nextRows =
        editingIndex === 'new'
          ? [...rows, cleaned as unknown as AiEndpoint]
          : rows.map((r, i) => (i === editingIndex ? (cleaned as unknown as AiEndpoint) : r))
      await api.saveEndpoints(nextRows)
      setFeedback({ kind: 'ok', text: ja ? 'エンジン設定を保存して反映しました。' : 'Saved and applied engine configuration.' })
      closeDrawer()
      onChanged()
    } catch (err) {
      if (err instanceof AdminApiError) {
        setFeedback({ kind: 'danger', text: err.detail ? `${err.code}: ${err.detail}` : err.code })
      } else {
        setFeedback({ kind: 'danger', text: ja ? '保存に失敗しました。' : 'Failed to save.' })
      }
    } finally {
      setSaving(false)
    }
  }

  const removeRow = async (index: number, id: string) => {
    if (!window.confirm(ja ? `エンジン "${id}" を削除しますか？` : `Delete engine "${id}"?`)) return
    setSaving(true)
    setFeedback(null)
    try {
      const nextRows = rows.filter((_, i) => i !== index)
      await api.saveEndpoints(nextRows)
      setFeedback({ kind: 'ok', text: ja ? `"${id}" を削除しました。` : `Deleted "${id}".` })
      onChanged()
    } catch (err) {
      setFeedback({ kind: 'danger', text: err instanceof AdminApiError ? err.detail ?? err.code : 'Error' })
    } finally {
      setSaving(false)
    }
  }

  const unloadRow = async (id: string) => {
    setUnloadingId(id)
    setFeedback(null)
    try {
      const res = await api.unloadEndpoint(id)
      if (res.released) {
        setFeedback({ kind: 'ok', text: ja ? `"${id}" のモデルを GPU から解放しました。` : `Unloaded "${id}".` })
      } else {
        setFeedback({ kind: 'danger', text: res.detail ?? (ja ? '解放できませんでした。' : 'Could not unload.') })
      }
      onChanged()
    } catch (err) {
      setFeedback({ kind: 'danger', text: err instanceof AdminApiError ? err.detail ?? err.code : 'Error' })
    } finally {
      setUnloadingId(null)
    }
  }

  const discover = async () => {
    const svc = draft.service
    if (svc !== 'ollama' && svc !== 'openai' && svc !== 'anthropic' && svc !== 'strata') return
    setDiscovering(true)
    setFeedback(null)
    try {
      const res = await api.discoverModels({
        service: svc,
        url: draft.url,
        api_key: (draft as { api_key?: string }).api_key || undefined,
        row_id: editingIndex !== 'new' ? draft.id : undefined,
      })
      setDiscoveredModels(res.models)
      if (res.models.length === 0) {
        setFeedback({ kind: 'danger', text: res.note ?? (ja ? 'モデルが見つかりませんでした。' : 'No models found.') })
      }
    } catch (err) {
      setFeedback({ kind: 'danger', text: err instanceof AdminApiError ? err.detail ?? err.code : 'Discover failed' })
    } finally {
      setDiscovering(false)
    }
  }

  const currentMeta = serviceMetaOf(draft.service)

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      {feedback && (
        <div className={`banner ${feedback.kind === 'ok' ? 'banner-ok' : 'banner-danger'}`}>
          <span style={{ flex: 1 }}>{feedback.text}</span>
          <button type="button" className="btn-ghost btn-sm" onClick={() => setFeedback(null)}>
            <X size={14} />
          </button>
        </div>
      )}

      {/* Filter & Actions Bar */}
      <div className="card" style={{ display: 'flex', flexWrap: 'wrap', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
          <button
            type="button"
            className={`btn btn-sm ${category === 'all' ? 'btn-primary' : ''}`}
            onClick={() => setCategory('all')}
          >
            {ja ? `すべて (${rows.length})` : `All (${rows.length})`}
          </button>
          {CATEGORIES.map((c) => {
            const count = rows.filter((r) => serviceMetaOf(r.service).category === c.id).length
            return (
              <button
                key={c.id}
                type="button"
                className={`btn btn-sm ${category === c.id ? 'btn-primary' : ''}`}
                onClick={() => setCategory(c.id)}
              >
                {ja ? `${c.labelJa} (${count})` : `${c.labelEn} (${count})`}
              </button>
            )
          })}
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          <div style={{ position: 'relative', width: 220 }}>
            <Search size={14} style={{ position: 'absolute', left: 10, top: '50%', transform: 'translateY(-50%)', color: 'var(--text-faint)' }} />
            <input
              type="text"
              className="input"
              style={{ paddingLeft: 30 }}
              placeholder={ja ? '名前・URL・モデルで検索' : 'Search name, URL, model'}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
          </div>
          <button type="button" className="btn btn-primary" onClick={openNew}>
            <Plus size={15} />
            <span>{ja ? 'エンジンを追加' : 'Add Engine'}</span>
          </button>
        </div>
      </div>

      {/* Engine List */}
      {filtered.length === 0 ? (
        <div className="card" style={{ textAlign: 'center', padding: 40, color: 'var(--text-faint)' }}>
          {ja ? '該当する AI エンジンがありません。' : 'No matching AI engines.'}
        </div>
      ) : (
        <div className="grid-2">
          {filtered.map(({ row, index, meta }) => {
            const rowId = row.id ?? ''
            const st = statusMap.get(rowId)
            const liveness = st?.liveness ?? 'unknown'
            return (
              <div key={`${rowId}-${index}`} className="card" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
                <div style={{ display: 'flex', alignItems: 'flex-start', justifyContent: 'space-between', gap: 10 }}>
                  <div>
                    <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                      <span style={{ fontWeight: 700, fontSize: 15 }}>{rowId || row.service}</span>
                      <span className="pill">{ja ? meta.labelJa : meta.labelEn}</span>
                      {row.group && <span className="pill pill-primary mono">GPU: {row.group}</span>}
                    </div>
                    <div className="mono" style={{ fontSize: 12, color: 'var(--text-faint)', marginTop: 4, wordBreak: 'break-all' }}>
                      {row.url}
                    </div>
                  </div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexShrink: 0 }}>
                    {liveness === 'up' ? (
                      <span className="pill pill-ok">
                        <CheckCircle2 size={12} />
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

                <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8, fontSize: 12.5, color: 'var(--text-muted)' }}>
                  {row.model && (
                    <span>
                      <strong>{ja ? 'モデル:' : 'Model:'}</strong> <span className="mono">{row.model}</span>
                    </span>
                  )}
                  {st?.loaded && <span className="pill pill-primary">{ja ? 'メモリ常駐中' : 'Loaded'}</span>}
                  {st?.busy && <span className="pill pill-warn">{ja ? '処理中' : 'Busy'}</span>}
                  {st?.error && (
                    <span style={{ color: 'var(--danger)', fontSize: 12 }}>{st.error}</span>
                  )}
                </div>

                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'flex-end', gap: 8, borderTop: '1px solid var(--border)', paddingTop: 10, marginTop: 'auto' }}>
                  {st?.loaded && rowId && (
                    <button
                      type="button"
                      className="btn btn-sm"
                      disabled={unloadingId === rowId}
                      onClick={() => unloadRow(rowId)}
                    >
                      <PowerOff size={13} />
                      <span>{unloadingId === rowId ? (ja ? '解放中…' : 'Unloading…') : ja ? 'GPU から解放' : 'Unload'}</span>
                    </button>
                  )}
                  <button type="button" className="btn btn-sm" onClick={() => openEdit(row, index)}>
                    <Edit3 size={13} />
                    <span>{ja ? '編集' : 'Edit'}</span>
                  </button>
                  <button type="button" className="btn btn-sm btn-danger" disabled={saving} onClick={() => removeRow(index, rowId || row.service)}>
                    <Trash2 size={13} />
                    <span>{ja ? '削除' : 'Delete'}</span>
                  </button>
                </div>
              </div>
            )
          })}
        </div>
      )}

      {/* Drawer for Add / Edit */}
      {editingIndex !== null && (
        <div className="overlay" role="dialog" aria-modal="true">
          <div className="drawer">
            <div className="drawer-header">
              <div>
                <h3 style={{ margin: 0, fontSize: 16 }}>
                  {editingIndex === 'new'
                    ? ja
                      ? '新しい AI エンジンを追加'
                      : 'Add AI Engine'
                    : ja
                      ? `エンジンを編集: ${draft.id}`
                      : `Edit Engine: ${draft.id}`}
                </h3>
              </div>
              <button type="button" className="btn-ghost btn-sm" onClick={closeDrawer}>
                <X size={18} />
              </button>
            </div>

            <div className="drawer-body">
              <div className="field">
                <label className="field-label">{ja ? 'サービスの種類' : 'Service Type'}</label>
                <select
                  className="select"
                  value={draft.service}
                  onChange={(e) => {
                    const nextService = e.target.value as AiServiceName
                    const nextMeta = serviceMetaOf(nextService)
                    setDraft((prev) => ({
                      ...prev,
                      service: nextService,
                      url: editingIndex === 'new' ? nextMeta.defaultUrl : prev.url,
                    }))
                    setDiscoveredModels([])
                  }}
                >
                  {SERVICE_CATALOG.map((item) => (
                    <option key={item.service} value={item.service}>
                      {ja ? `${item.labelJa} (${item.service})` : `${item.labelEn} (${item.service})`}
                    </option>
                  ))}
                </select>
              </div>

              <div className="grid-2">
                <div className="field">
                  <label className="field-label">{ja ? '識別 ID（任意の名前）' : 'Row ID'}</label>
                  <input
                    className="input mono"
                    value={draft.id}
                    onChange={(e) => setDraft({ ...draft, id: e.target.value })}
                    placeholder="e.g. main-llm"
                  />
                </div>
                <div className="field">
                  <label className="field-label">{ja ? 'GPU グループ' : 'GPU Group'}</label>
                  <input
                    className="input mono"
                    value={draft.group ?? ''}
                    onChange={(e) => setDraft({ ...draft, group: e.target.value })}
                    placeholder="local / remote1"
                  />
                </div>
              </div>

              <div className="field">
                <label className="field-label">{ja ? '接続先 URL' : 'Endpoint URL'}</label>
                <input
                  className="input mono"
                  value={draft.url}
                  onChange={(e) => setDraft({ ...draft, url: e.target.value })}
                  placeholder={currentMeta.defaultUrl}
                />
              </div>

              <div className="field">
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <label className="field-label">{ja ? 'モデル名' : 'Model Name'}</label>
                  {currentMeta.supportsDiscover && (
                    <button type="button" className="btn btn-sm" disabled={discovering || !draft.url} onClick={discover}>
                      <DownloadCloud size={13} />
                      <span>{discovering ? (ja ? '取得中…' : 'Fetching…') : ja ? 'サーバーから取得' : 'Discover'}</span>
                    </button>
                  )}
                </div>
                <input
                  className="input mono"
                  value={draft.model ?? ''}
                  onChange={(e) => setDraft({ ...draft, model: e.target.value })}
                  placeholder={ja ? '例: qwen3:8b（空欄可のサービスあり）' : 'e.g. qwen3:8b'}
                />
                {discoveredModels.length > 0 && (
                  <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, marginTop: 6 }}>
                    {discoveredModels.map((m) => (
                      <button
                        key={m.id}
                        type="button"
                        className={`btn btn-sm ${draft.model === m.id ? 'btn-primary' : ''}`}
                        onClick={() => setDraft({ ...draft, model: m.id })}
                      >
                        {m.id}
                      </button>
                    ))}
                  </div>
                )}
              </div>

              <div className="field">
                <label className="field-label">{ja ? 'API キー（必要な場合のみ）' : 'API Key (Optional)'}</label>
                <input
                  type="password"
                  className="input mono"
                  value={(draft as { api_key?: string }).api_key ?? ''}
                  onChange={(e) => setDraft({ ...draft, api_key: e.target.value } as AiEndpoint)}
                  placeholder={editingIndex === 'new' ? 'sk-...' : ja ? '変更する場合のみ入力' : 'Leave blank to keep'}
                />
              </div>

              <div>
                <button type="button" className="btn btn-ghost btn-sm" onClick={() => setShowAdvanced((v) => !v)}>
                  {showAdvanced ? (ja ? '▼ 詳細設定を閉じる' : '▼ Hide Advanced') : ja ? '▶ 詳細設定（VRAM・上限など）' : '▶ Advanced Settings'}
                </button>
                {showAdvanced && (
                  <div style={{ marginTop: 10, padding: 12, borderRadius: 8, background: 'var(--bg-subtle)', display: 'flex', flexDirection: 'column', gap: 12 }}>
                    <div className="grid-2">
                      <div className="field">
                        <label className="field-label">VRAM (MB)</label>
                        <input
                          type="number"
                          className="input"
                          value={(draft as { vram_mb?: number }).vram_mb ?? ''}
                          onChange={(e) =>
                            setDraft({ ...draft, vram_mb: e.target.value ? Number(e.target.value) : undefined } as AiEndpoint)
                          }
                        />
                      </div>
                      <div className="field">
                        <label className="field-label">{ja ? '最大長（秒）' : 'Max Duration (sec)'}</label>
                        <input
                          type="number"
                          className="input"
                          value={(draft as { max_duration?: number }).max_duration ?? ''}
                          onChange={(e) =>
                            setDraft({ ...draft, max_duration: e.target.value ? Number(e.target.value) : undefined } as AiEndpoint)
                          }
                        />
                      </div>
                    </div>
                    <div className="grid-2">
                      <div className="field">
                        <label className="field-label">{ja ? '最大画像辺 (px)' : 'Max Image Side (px)'}</label>
                        <input
                          type="number"
                          className="input"
                          value={(draft as { max_image_side?: number }).max_image_side ?? ''}
                          onChange={(e) =>
                            setDraft({ ...draft, max_image_side: e.target.value ? Number(e.target.value) : undefined } as AiEndpoint)
                          }
                        />
                      </div>
                      <div className="field">
                        <label className="field-label">{ja ? '最大画像枚数' : 'Max Images'}</label>
                        <input
                          type="number"
                          className="input"
                          value={(draft as { max_images?: number }).max_images ?? ''}
                          onChange={(e) =>
                            setDraft({ ...draft, max_images: e.target.value ? Number(e.target.value) : undefined } as AiEndpoint)
                          }
                        />
                      </div>
                    </div>
                  </div>
                )}
              </div>
            </div>

            <div className="drawer-footer">
              <button type="button" className="btn" onClick={closeDrawer} disabled={saving}>
                {ja ? 'キャンセル' : 'Cancel'}
              </button>
              <button type="button" className="btn btn-primary" onClick={saveDraft} disabled={saving || !(draft.id ?? '').trim() || !draft.url.trim()}>
                {saving ? (ja ? '保存中…' : 'Saving…') : ja ? '保存して反映' : 'Save & Apply'}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  )
}
