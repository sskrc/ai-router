import { useState, type FormEvent } from 'react'
import { KeyRound, Waypoints } from 'lucide-react'
import { AdminApiError, adminApi } from '../api'
import type { Lang } from '../session'

interface Props {
  lang: Lang
  onSuccess: (token: string) => void
}

export const SignIn: React.FC<Props> = ({ lang, onSuccess }) => {
  const [token, setToken] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const ja = lang === 'ja'

  const submit = async (event: FormEvent) => {
    event.preventDefault()
    const trimmed = token.trim()
    if (!trimmed) return
    setBusy(true)
    setError(null)
    try {
      await adminApi(trimmed).tokens()
      onSuccess(trimmed)
    } catch (err) {
      if (err instanceof AdminApiError) {
        if (err.status === 401 || err.status === 403) {
          setError(ja ? 'トークンが無効、または管理者権限がありません。' : 'Invalid token or missing admin permission.')
        } else {
          setError(ja ? `接続エラー (${err.code})` : `Connection error (${err.code})`)
        }
      } else {
        setError(ja ? 'ルーターに接続できません。' : 'Cannot reach the router.')
      }
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="signin-wrap">
      <form className="signin-card" onSubmit={submit}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
          <div className="beta-brand-mark">
            <Waypoints size={18} aria-hidden="true" />
          </div>
          <div>
            <div className="beta-brand-title">
              AI-Router Studio
              <span className="beta-brand-badge">Beta</span>
            </div>
            <div style={{ fontSize: 12.5, color: 'var(--text-faint)' }}>
              {ja ? '管理者トークンでサインイン' : 'Sign in with an admin token'}
            </div>
          </div>
        </div>

        <div className="field">
          <label className="field-label" htmlFor="beta-token-input">
            {ja ? '管理者 API トークン' : 'Admin API Token'}
          </label>
          <input
            id="beta-token-input"
            type="password"
            className="input mono"
            placeholder="air_..."
            autoComplete="off"
            value={token}
            onChange={(e) => setToken(e.target.value)}
            disabled={busy}
          />
          <span className="field-hint">
            {ja
              ? 'トークンはこのブラウザタブのセッションにのみ保存されます。'
              : 'Stored only in this browser tab session.'}
          </span>
        </div>

        {error && (
          <div className="banner banner-danger" role="alert">
            <span>{error}</span>
          </div>
        )}

        <button type="submit" className="btn btn-primary" disabled={busy || !token.trim()}>
          <KeyRound size={15} aria-hidden="true" />
          <span>{busy ? (ja ? '確認中…' : 'Checking…') : ja ? 'サインイン' : 'Sign in'}</span>
        </button>

        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', fontSize: 12, color: 'var(--text-faint)' }}>
          <a href="/ui/">{ja ? '← 現行 UI (/ui/) へ戻る' : '← Switch to Classic UI (/ui/)'}</a>
        </div>
      </form>
    </div>
  )
}
