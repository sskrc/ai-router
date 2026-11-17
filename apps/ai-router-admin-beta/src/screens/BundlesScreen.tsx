import { useEffect, useState } from 'react'
import { Layers, Plus, Save, Trash2 } from 'lucide-react'
import { AdminApiError, type AdminApi } from '../api'
import type { Lang } from '../session'
import type { AiEndpoint, Bundle } from '../types'

interface Props {
  lang: Lang
  api: AdminApi
  bundles: Bundle[]
  endpoints: AiEndpoint[]
  onChanged: () => void
}

export const BundlesScreen: React.FC<Props> = ({ lang, api, bundles, endpoints, onChanged }) => {
  const ja = lang === 'ja'
  const [list, setList] = useState<Bundle[]>(bundles)
  const [selectedId, setSelectedId] = useState<string | null>(bundles[0]?.id ?? null)
  const [saving, setSaving] = useState(false)
  const [message, setMessage] = useState<{ kind: 'ok' | 'danger'; text: string } | null>(null)

  useEffect(() => {
    setList(bundles)
    if (bundles.length > 0 && !bundles.some((b) => b.id === selectedId)) {
      setSelectedId(bundles[0].id)
    }
  }, [bundles, selectedId])

  const selected = list.find((b) => b.id === selectedId) ?? null

  const addBundle = () => {
    const base = 'bundle'
    let n = list.length + 1
    while (list.some((b) => b.id === `${base}-${n}`)) n += 1
    const created: Bundle = { id: `${base}-${n}`, label: '', members: [] }
    setList((prev) => [...prev, created])
    setSelectedId(created.id)
  }

  const updateSelected = (patch: Partial<Bundle>) => {
    if (!selected) return
    const nextId = patch.id ?? selected.id
    setList((prev) => prev.map((b) => (b.id === selected.id ? { ...b, ...patch } : b)))
    if (patch.id !== undefined) setSelectedId(nextId)
  }

  const toggleMember = (rowId: string) => {
    if (!selected) return
    const exists = selected.members.includes(rowId)
    const members = exists ? selected.members.filter((m) => m !== rowId) : [...selected.members, rowId]
    updateSelected({ members })
  }

  const removeBundle = (id: string) => {
    const next = list.filter((b) => b.id !== id)
    setList(next)
    if (selectedId === id) setSelectedId(next[0]?.id ?? null)
  }

  const saveAll = async () => {
    setSaving(true)
    setMessage(null)
    try {
      await api.saveBundles(
        list.map((b) => ({
          id: b.id.trim(),
          label: b.label?.trim() || undefined,
          members: b.members,
        })),
      )
      setMessage({ kind: 'ok', text: ja ? 'バンドルを保存しました。' : 'Bundles saved.' })
      onChanged()
    } catch (err) {
      setMessage({
        kind: 'danger',
        text: err instanceof AdminApiError ? err.detail ?? err.code : ja ? '保存に失敗しました。' : 'Save failed.',
      })
    } finally {
      setSaving(false)
    }
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      {message && (
        <div className={`banner ${message.kind === 'ok' ? 'banner-ok' : 'banner-danger'}`}>
          <span>{message.text}</span>
        </div>
      )}

      <div className="card" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12, flexWrap: 'wrap' }}>
        <div>
          <h2 className="card-title">{ja ? 'モデルバンドルとは？' : 'What are Model Bundles?'}</h2>
          <p className="card-desc">
            {ja
              ? '複数のエンジンを 1 つの仮想モデル名にまとめ、アプリ側がモデル名を指定するだけで適切なエンジンに振り分けます。'
              : 'Group multiple engine rows under one virtual model name for automatic routing.'}
          </p>
        </div>
        <div style={{ display: 'flex', gap: 8 }}>
          <button type="button" className="btn" onClick={addBundle}>
            <Plus size={14} />
            <span>{ja ? '新規バンドル' : 'New Bundle'}</span>
          </button>
          <button type="button" className="btn btn-primary" disabled={saving} onClick={saveAll}>
            <Save size={14} />
            <span>{saving ? (ja ? '保存中…' : 'Saving…') : ja ? '変更を保存' : 'Save Changes'}</span>
          </button>
        </div>
      </div>

      <div className="grid-2" style={{ alignItems: 'start' }}>
        <div className="card" style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          <div style={{ fontWeight: 600, fontSize: 13.5, marginBottom: 4 }}>
            {ja ? `バンドル一覧 (${list.length})` : `Bundles (${list.length})`}
          </div>
          {list.length === 0 ? (
            <div style={{ color: 'var(--text-faint)', fontSize: 13, padding: '12px 0' }}>
              {ja ? 'バンドルはまだありません。「新規バンドル」から作成できます。' : 'No bundles yet.'}
            </div>
          ) : (
            list.map((b) => (
              <button
                key={b.id}
                type="button"
                className={`beta-nav-item ${selected?.id === b.id ? 'is-active' : ''}`}
                style={{ border: '1px solid var(--border)' }}
                onClick={() => setSelectedId(b.id)}
              >
                <Layers size={15} />
                <div style={{ minWidth: 0, flex: 1 }}>
                  <div className="mono" style={{ fontWeight: 600 }}>{b.id}</div>
                  {b.label && <div style={{ fontSize: 11.5, color: 'var(--text-faint)' }}>{b.label}</div>}
                </div>
                <span className="beta-nav-badge">{b.members.length}</span>
              </button>
            ))
          )}
        </div>

        <div className="card">
          {!selected ? (
            <div style={{ color: 'var(--text-faint)', fontSize: 13 }}>
              {ja ? '左の一覧からバンドルを選択してください。' : 'Select a bundle from the list.'}
            </div>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                <h3 style={{ margin: 0, fontSize: 15 }}>{ja ? 'バンドル設定' : 'Bundle Settings'}</h3>
                <button type="button" className="btn btn-sm btn-danger" onClick={() => removeBundle(selected.id)}>
                  <Trash2 size={13} />
                  <span>{ja ? '削除' : 'Remove'}</span>
                </button>
              </div>

              <div className="grid-2">
                <div className="field">
                  <label className="field-label">{ja ? 'モデル名 (ID)' : 'Bundle ID'}</label>
                  <input
                    className="input mono"
                    value={selected.id}
                    onChange={(e) => updateSelected({ id: e.target.value })}
                  />
                </div>
                <div className="field">
                  <label className="field-label">{ja ? '説明・ラベル（任意）' : 'Label (Optional)'}</label>
                  <input
                    className="input"
                    value={selected.label ?? ''}
                    onChange={(e) => updateSelected({ label: e.target.value })}
                    placeholder={ja ? '例: 汎用チャット' : 'e.g. General Chat'}
                  />
                </div>
              </div>

              <div className="field">
                <label className="field-label">
                  {ja ? `含めるエンジン (${selected.members.length} 件選択中)` : `Member Engines (${selected.members.length})`}
                </label>
                <div style={{ display: 'flex', flexDirection: 'column', gap: 6, maxHeight: 320, overflowY: 'auto' }}>
                  {endpoints.filter((ep) => Boolean(ep.id)).map((ep) => {
                    const epId = ep.id ?? ''
                    const checked = selected.members.includes(epId)
                    return (
                      <label
                        key={epId}
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          gap: 10,
                          padding: '8px 10px',
                          borderRadius: 8,
                          border: '1px solid var(--border)',
                          background: checked ? 'var(--primary-soft)' : 'transparent',
                          cursor: 'pointer',
                        }}
                      >
                        <input type="checkbox" checked={checked} onChange={() => toggleMember(epId)} />
                        <span className="mono" style={{ fontWeight: 600, fontSize: 13 }}>{epId}</span>
                        <span className="pill">{ep.service}</span>
                        {ep.model && <span className="mono" style={{ fontSize: 11.5, color: 'var(--text-faint)' }}>{ep.model}</span>}
                      </label>
                    )
                  })}
                </div>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  )
}
