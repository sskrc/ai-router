import { useState } from 'react'
import { Check, Copy, KeyRound, Plus, Shield, Trash2, X } from 'lucide-react'
import { AdminApiError, type AdminApi } from '../api'
import { formatBytes } from '../catalog'
import type { Lang } from '../session'
import { CLASSES, SERVICE_KINDS, type Policy, type ServiceKind, type TokenRow } from '../types'

interface Props {
  lang: Lang
  api: AdminApi
  tokens: TokenRow[]
  onChanged: () => void
}

const PRESETS: { id: string; labelJa: string; labelEn: string; descJa: string; descEn: string; policy: Policy }[] = [
  {
    id: 'chat',
    labelJa: 'チャット・検索アプリ用',
    labelEn: 'Chat & Search App',
    descJa: 'LLM・埋め込み・Web検索・OCR を許可',
    descEn: 'Allows LLM, embedding, search, OCR',
    policy: {
      models: ['*'],
      services: ['llm', 'embedding', 'search', 'ocr'],
      external_providers: false,
      default_class: 'interactive',
      max_class: 'interactive',
      concurrency: { interactive: 8, user_job: 4, batch: 2 },
      files_bytes: 50 * 1024 * 1024,
      files_ttl_seconds: 3600,
      rate_per_minute: 120,
      admin: false,
    },
  },
  {
    id: 'media',
    labelJa: '画像・動画・音楽生成用',
    labelEn: 'Media Generation App',
    descJa: '画像・動画・3D・音楽・音声・ファイル保存を許可',
    descEn: 'Allows image, video, mesh, music, speech & files',
    policy: {
      models: ['*'],
      services: ['image-gen', 'video-gen', 'mesh-gen', 'music', 'tts', 'whisper', 'separation', 'upscale'],
      external_providers: false,
      default_class: 'user_job',
      max_class: 'interactive',
      concurrency: { interactive: 4, user_job: 4, batch: 4 },
      files_bytes: 512 * 1024 * 1024,
      files_ttl_seconds: 86400,
      rate_per_minute: 60,
      admin: false,
    },
  },
  {
    id: 'full',
    labelJa: '全サービス許可（標準アプリ）',
    labelEn: 'All Services (App)',
    descJa: '管理権限以外のすべての AI サービスを許可',
    descEn: 'All AI services without admin privileges',
    policy: {
      models: ['*'],
      services: [...SERVICE_KINDS],
      external_providers: true,
      default_class: 'interactive',
      max_class: 'interactive',
      concurrency: { interactive: 8, user_job: 8, batch: 8 },
      files_bytes: 512 * 1024 * 1024,
      files_ttl_seconds: 86400,
      rate_per_minute: 180,
      admin: false,
    },
  },
  {
    id: 'admin',
    labelJa: '管理者トークン',
    labelEn: 'Administrator',
    descJa: '管理画面や設定 API へのアクセスを許可',
    descEn: 'Full access including admin settings',
    policy: {
      models: ['*'],
      services: [...SERVICE_KINDS],
      external_providers: true,
      default_class: 'interactive',
      max_class: 'interactive',
      concurrency: { interactive: 16, user_job: 16, batch: 16 },
      files_bytes: 1024 * 1024 * 1024,
      files_ttl_seconds: 86400,
      rate_per_minute: 600,
      admin: true,
    },
  },
]

export const TokensScreen: React.FC<Props> = ({ lang, api, tokens, onChanged }) => {
  const ja = lang === 'ja'
  const [drawerOpen, setDrawerOpen] = useState(false)
  const [editingToken, setEditingToken] = useState<TokenRow | null>(null)
  const [name, setName] = useState('')
  const [policy, setPolicy] = useState<Policy>(() => PRESETS[2].policy)
  const [createdSecret, setCreatedSecret] = useState<{ name: string; secret: string } | null>(null)
  const [copied, setCopied] = useState(false)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const openCreate = () => {
    setEditingToken(null)
    setName('')
    setPolicy({ ...PRESETS[2].policy, concurrency: { ...PRESETS[2].policy.concurrency }, services: [...PRESETS[2].policy.services], models: [...PRESETS[2].policy.models] })
    setError(null)
    setDrawerOpen(true)
  }

  const openEdit = (token: TokenRow) => {
    setEditingToken(token)
    setName(token.name)
    setPolicy({ ...token.policy, concurrency: { ...token.policy.concurrency }, services: [...token.policy.services], models: [...token.policy.models] })
    setError(null)
    setDrawerOpen(true)
  }

  const toggleService = (svc: ServiceKind) => {
    setPolicy((prev) => ({
      ...prev,
      services: prev.services.includes(svc) ? prev.services.filter((s) => s !== svc) : [...prev.services, svc],
    }))
  }

  const submit = async () => {
    setSaving(true)
    setError(null)
    try {
      if (editingToken) {
        await api.setTokenPolicy(editingToken.id, policy)
      } else {
        const res = await api.createToken(name.trim(), policy)
        setCreatedSecret({ name: res.token.name, secret: res.secret })
        setCopied(false)
      }
      setDrawerOpen(false)
      onChanged()
    } catch (err) {
      setError(err instanceof AdminApiError ? err.detail ?? err.code : ja ? '保存に失敗しました。' : 'Failed.')
    } finally {
      setSaving(false)
    }
  }

  const revoke = async (token: TokenRow) => {
    if (!window.confirm(ja ? `トークン "${token.name}" を失効させますか？` : `Revoke token "${token.name}"?`)) return
    try {
      await api.revokeToken(token.id)
      onChanged()
    } catch (err) {
      window.alert(err instanceof AdminApiError ? err.detail ?? err.code : 'Error')
    }
  }

  const copySecret = async (text: string) => {
    await navigator.clipboard.writeText(text)
    setCopied(true)
    setTimeout(() => setCopied(false), 2000)
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      {createdSecret && (
        <div className="banner banner-ok" style={{ flexDirection: 'column', gap: 8 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', width: '100%' }}>
            <strong>
              {ja
                ? `トークン "${createdSecret.name}" を発行しました（このシークレットは一度しか表示されません）`
                : `Token "${createdSecret.name}" created (shown once)`}
            </strong>
            <button type="button" className="btn-ghost btn-sm" onClick={() => setCreatedSecret(null)}>
              <X size={14} />
            </button>
          </div>
          <div style={{ display: 'flex', gap: 8, width: '100%', alignItems: 'center' }}>
            <code className="input mono" style={{ flex: 1 }}>{createdSecret.secret}</code>
            <button type="button" className="btn btn-primary btn-sm" onClick={() => copySecret(createdSecret.secret)}>
              {copied ? <Check size={14} /> : <Copy size={14} />}
              <span>{copied ? (ja ? 'コピー完了' : 'Copied') : ja ? 'コピー' : 'Copy'}</span>
            </button>
          </div>
        </div>
      )}

      <div className="card" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
        <div>
          <h2 className="card-title">{ja ? 'API トークン管理' : 'API Tokens'}</h2>
          <p className="card-desc">
            {ja
              ? 'アプリやユーザーごとに、使えるサービス・ファイル容量・レート制限を設定してトークンを発行します。'
              : 'Issue scoped tokens with service permissions, file quotas, and rate limits.'}
          </p>
        </div>
        <button type="button" className="btn btn-primary" onClick={openCreate}>
          <Plus size={15} />
          <span>{ja ? '新しいトークンを発行' : 'Issue Token'}</span>
        </button>
      </div>

      <div className="grid-2">
        {tokens.map((tok) => {
          const revoked = tok.revoked_at != null
          return (
            <div key={tok.id} className="card" style={{ opacity: revoked ? 0.6 : 1, display: 'flex', flexDirection: 'column', gap: 10 }}>
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                  <KeyRound size={15} />
                  <span style={{ fontWeight: 700, fontSize: 15 }}>{tok.name}</span>
                  {tok.policy.admin && (
                    <span className="pill pill-primary">
                      <Shield size={11} />
                      Admin
                    </span>
                  )}
                </div>
                {revoked ? (
                  <span className="pill pill-danger">{ja ? '失効済み' : 'Revoked'}</span>
                ) : (
                  <span className="pill pill-ok">{ja ? '有効' : 'Active'}</span>
                )}
              </div>

              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 5 }}>
                {tok.policy.services.map((svc) => (
                  <span key={svc} className="pill">{svc}</span>
                ))}
              </div>

              <div style={{ fontSize: 12, color: 'var(--text-muted)', display: 'flex', flexWrap: 'wrap', gap: 12 }}>
                <span>{ja ? '最高優先度:' : 'Max class:'} <strong>{tok.policy.max_class}</strong></span>
                <span>{ja ? '上限:' : 'Rate:'} <strong>{tok.policy.rate_per_minute}/min</strong></span>
                <span>{ja ? 'ファイル枠:' : 'Files:'} <strong>{formatBytes(tok.policy.files_bytes)}</strong></span>
              </div>

              {!revoked && (
                <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8, borderTop: '1px solid var(--border)', paddingTop: 10, marginTop: 'auto' }}>
                  <button type="button" className="btn btn-sm" onClick={() => openEdit(tok)}>
                    {ja ? '権限を編集' : 'Edit Policy'}
                  </button>
                  <button type="button" className="btn btn-sm btn-danger" onClick={() => revoke(tok)}>
                    <Trash2 size={13} />
                    <span>{ja ? '失効' : 'Revoke'}</span>
                  </button>
                </div>
              )}
            </div>
          )
        })}
      </div>

      {drawerOpen && (
        <div className="overlay" role="dialog" aria-modal="true">
          <div className="drawer">
            <div className="drawer-header">
              <h3 style={{ margin: 0, fontSize: 16 }}>
                {editingToken ? (ja ? `権限を編集: ${editingToken.name}` : `Edit Policy: ${editingToken.name}`) : ja ? '新しいトークンを発行' : 'Issue New Token'}
              </h3>
              <button type="button" className="btn-ghost btn-sm" onClick={() => setDrawerOpen(false)}>
                <X size={18} />
              </button>
            </div>

            <div className="drawer-body">
              {error && <div className="banner banner-danger">{error}</div>}

              {!editingToken && (
                <>
                  <div className="field">
                    <label className="field-label">{ja ? 'トークン名（用途が分かる名前）' : 'Token Name'}</label>
                    <input
                      className="input"
                      value={name}
                      onChange={(e) => setName(e.target.value)}
                      placeholder={ja ? '例: my-chat-app' : 'e.g. my-chat-app'}
                    />
                  </div>

                  <div className="field">
                    <label className="field-label">{ja ? '用途別プリセット（ワンクリック設定）' : 'Quick Presets'}</label>
                    <div className="grid-2">
                      {PRESETS.map((p) => (
                        <button
                          key={p.id}
                          type="button"
                          className="card"
                          style={{ padding: 10, textAlign: 'left', cursor: 'pointer' }}
                          onClick={() =>
                            setPolicy({
                              ...p.policy,
                              concurrency: { ...p.policy.concurrency },
                              services: [...p.policy.services],
                              models: [...p.policy.models],
                            })
                          }
                        >
                          <div style={{ fontWeight: 600, fontSize: 12.5 }}>{ja ? p.labelJa : p.labelEn}</div>
                          <div style={{ fontSize: 11.5, color: 'var(--text-faint)' }}>{ja ? p.descJa : p.descEn}</div>
                        </button>
                      ))}
                    </div>
                  </div>
                </>
              )}

              <div className="field">
                <label className="field-label">{ja ? '許可する AI サービス' : 'Allowed Services'}</label>
                <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
                  {SERVICE_KINDS.map((svc) => {
                    const active = policy.services.includes(svc)
                    return (
                      <button
                        key={svc}
                        type="button"
                        className={`btn btn-sm ${active ? 'btn-primary' : ''}`}
                        onClick={() => toggleService(svc)}
                      >
                        {svc}
                      </button>
                    )
                  })}
                </div>
              </div>

              <div className="grid-2">
                <div className="field">
                  <label className="field-label">{ja ? '最高優先度クラス' : 'Max Lease Class'}</label>
                  <select
                    className="select"
                    value={policy.max_class}
                    onChange={(e) => setPolicy({ ...policy, max_class: e.target.value as Policy['max_class'] })}
                  >
                    {CLASSES.map((c) => (
                      <option key={c} value={c}>{c}</option>
                    ))}
                  </select>
                </div>
                <div className="field">
                  <label className="field-label">{ja ? 'レート制限 (回/分)' : 'Rate Limit (/min)'}</label>
                  <input
                    type="number"
                    className="input"
                    value={policy.rate_per_minute}
                    onChange={(e) => setPolicy({ ...policy, rate_per_minute: Number(e.target.value) || 0 })}
                  />
                </div>
              </div>

              <div className="grid-2">
                <div className="field">
                  <label className="field-label">{ja ? 'ファイル容量上限 (MB)' : 'File Quota (MB)'}</label>
                  <input
                    type="number"
                    className="input"
                    value={Math.round(policy.files_bytes / (1024 * 1024))}
                    onChange={(e) => setPolicy({ ...policy, files_bytes: (Number(e.target.value) || 0) * 1024 * 1024 })}
                  />
                </div>
                <div className="field">
                  <label className="field-label">{ja ? '管理権限 (Admin)' : 'Admin Privilege'}</label>
                  <label style={{ display: 'flex', alignItems: 'center', gap: 8, paddingTop: 8, cursor: 'pointer' }}>
                    <input
                      type="checkbox"
                      checked={policy.admin}
                      onChange={(e) => setPolicy({ ...policy, admin: e.target.checked })}
                    />
                    <span>{ja ? '管理画面・設定変更を許可する' : 'Allow admin API'}</span>
                  </label>
                </div>
              </div>
            </div>

            <div className="drawer-footer">
              <button type="button" className="btn" onClick={() => setDrawerOpen(false)} disabled={saving}>
                {ja ? 'キャンセル' : 'Cancel'}
              </button>
              <button type="button" className="btn btn-primary" onClick={submit} disabled={saving || (!editingToken && !name.trim())}>
                {saving ? (ja ? '処理中…' : 'Saving…') : editingToken ? (ja ? '保存する' : 'Save') : ja ? 'トークンを発行' : 'Issue Token'}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  )
}
