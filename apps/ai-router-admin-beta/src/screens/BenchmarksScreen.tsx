import { useEffect, useState } from 'react'
import { Play, Square } from 'lucide-react'
import { AdminApiError, type AdminApi } from '../api'
import type { Lang } from '../session'
import type { BenchGrade, BenchmarksAnswer } from '../types'

interface Props {
  lang: Lang
  api: AdminApi
  data: BenchmarksAnswer | null
  onRefresh: () => void
}

const gradePill = (grade?: BenchGrade): string => {
  if (grade === 'A') return 'pill-ok'
  if (grade === 'B') return 'pill-primary'
  if (grade === 'C') return 'pill-warn'
  if (grade === 'D') return 'pill-danger'
  return ''
}

export const BenchmarksScreen: React.FC<Props> = ({ lang, api, data, onRefresh }) => {
  const ja = lang === 'ja'
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const running = data?.running ?? false

  useEffect(() => {
    if (!running) return undefined
    const timer = window.setInterval(onRefresh, 1500)
    return () => window.clearInterval(timer)
  }, [running, onRefresh])

  const start = async () => {
    setBusy(true)
    setError(null)
    try {
      await api.startBenchmark()
      onRefresh()
    } catch (err) {
      setError(err instanceof AdminApiError ? err.detail ?? err.code : 'Failed to start')
    } finally {
      setBusy(false)
    }
  }

  const cancel = async () => {
    setBusy(true)
    setError(null)
    try {
      await api.cancelBenchmark()
      onRefresh()
    } catch (err) {
      setError(err instanceof AdminApiError ? err.detail ?? err.code : 'Failed to stop')
    } finally {
      setBusy(false)
    }
  }

  const progress = data?.progress
  const pct = progress && progress.total > 0 ? Math.round((progress.done / progress.total) * 100) : 0

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      {error && <div className="banner banner-danger">{error}</div>}

      <div className="card" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12, flexWrap: 'wrap' }}>
        <div>
          <h2 className="card-title">{ja ? 'ベンチマーク（応答速度の計測）' : 'Benchmarks'}</h2>
          <p className="card-desc">
            {ja
              ? '登録済みエンジンの実際の応答速度やスループットを計測し、A〜D ランクで可視化します。'
              : 'Measure latency and throughput across registered engines.'}
          </p>
        </div>
        {running ? (
          <button type="button" className="btn btn-danger" disabled={busy} onClick={cancel}>
            <Square size={14} />
            <span>{ja ? '計測を停止' : 'Stop'}</span>
          </button>
        ) : (
          <button type="button" className="btn btn-primary" disabled={busy} onClick={start}>
            <Play size={14} />
            <span>{ja ? '一括計測を開始' : 'Run All Benchmarks'}</span>
          </button>
        )}
      </div>

      {running && progress && (
        <div className="card">
          <div style={{ display: 'flex', justifyContent: 'space-between', marginBottom: 8, fontSize: 13 }}>
            <span>
              {ja ? '計測中:' : 'Measuring:'}{' '}
              <strong className="mono">{progress.current_row_id ?? '…'}</strong>
            </span>
            <span>
              {progress.done} / {progress.total} ({pct}%)
            </span>
          </div>
          <div className="progress-track">
            <div className="progress-fill" style={{ width: `${pct}%` }} />
          </div>
        </div>
      )}

      <div className="card">
        {!data || data.results.length === 0 ? (
          <div style={{ color: 'var(--text-faint)', fontSize: 13 }}>
            {ja ? 'まだ計測結果がありません。「一括計測を開始」から実行できます。' : 'No benchmark results yet.'}
          </div>
        ) : (
          <div className="table-wrap">
            <table className="table">
              <thead>
                <tr>
                  <th>{ja ? 'エンジン ID' : 'Engine'}</th>
                  <th>{ja ? 'サービス' : 'Service'}</th>
                  <th>{ja ? 'ランク' : 'Grade'}</th>
                  <th>{ja ? '状態' : 'Status'}</th>
                  <th>{ja ? 'サマリー・計測値' : 'Summary & Metrics'}</th>
                  <th>{ja ? '所要時間' : 'Duration'}</th>
                </tr>
              </thead>
              <tbody>
                {data.results.map((r) => (
                  <tr key={r.row_id}>
                    <td className="mono" style={{ fontWeight: 600 }}>{r.row_id}</td>
                    <td>
                      <span className="pill">{r.service}</span>
                    </td>
                    <td>
                      {r.grade ? (
                        <span className={`pill ${gradePill(r.grade)}`}>{r.grade}</span>
                      ) : (
                        '—'
                      )}
                    </td>
                    <td>
                      {r.status === 'ok' ? (
                        <span className="pill pill-ok">OK</span>
                      ) : r.status === 'failed' ? (
                        <span className="pill pill-danger">FAILED</span>
                      ) : (
                        <span className="pill">SKIPPED</span>
                      )}
                    </td>
                    <td>
                      <div>{r.summary}</div>
                      {r.metrics.length > 0 && (
                        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, marginTop: 4 }}>
                          {r.metrics.map((m) => (
                            <span key={m.key} className="pill mono">
                              {m.key}: {m.value} {m.unit}
                            </span>
                          ))}
                        </div>
                      )}
                      {r.error && (
                        <div style={{ color: 'var(--danger)', fontSize: 12, marginTop: 2 }}>
                          {r.error.code}: {r.error.message}
                        </div>
                      )}
                    </td>
                    <td className="mono">{(r.took_ms / 1000).toFixed(2)}s</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </div>
  )
}
