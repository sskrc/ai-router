import { useCallback, useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Info, RefreshCw } from 'lucide-react'
import ErrorNote from '../../components/ErrorNote'
import SelectMenu from '../../components/SelectMenu'
import type { SelectMenuOption } from '../../components/SelectMenu'
import { useLoad } from '../../components/useLoad'
import { REFRESH_EVERY_MS } from '../../refresh'
import { useSession } from '../../SessionContext'
import { latencyText, timeText } from '../../utils/format'
import { rowName } from '../endpoints/editor/endpointRows'
import { filterEntries, modelNameOf, succeeded, tokenNamesOf } from './activityView'
import styles from './ActivityScreen.module.css'

const ALL = ''

/**
 * The record: the latest calls the router answered (a call, who made it, the model, how it ended, how long it took and
 * how long it waited for the GPU), newest first, with the failed ones to pick out and a model or a token to narrow to.
 * It is the router's memory only: a restart empties it, and it never holds what was sent or answered. A router that has
 * no such call yet says so instead of showing an empty table.
 */
const ActivityScreen: React.FC = () => {
  const { t, i18n } = useTranslation()
  const { api } = useSession()
  const [tick, setTick] = useState(0)
  const [failed, setFailed] = useState(false)
  const [rowId, setRowId] = useState(ALL)
  const [token, setToken] = useState(ALL)
  useEffect(() => {
    const beat = () => {
      if (!document.hidden) setTick((n) => n + 1)
    }
    const every = setInterval(beat, REFRESH_EVERY_MS)
    document.addEventListener('visibilitychange', beat)
    return () => {
      clearInterval(every)
      document.removeEventListener('visibilitychange', beat)
    }
  }, [])
  const activity = useLoad(useCallback((signal: AbortSignal) => api.activity({ limit: 500, failed }, signal), [api, failed]), tick)
  const endpoints = useLoad(useCallback((signal: AbortSignal) => api.endpoints(signal), [api]))
  const rows = useMemo(() => endpoints.data?.rows ?? [], [endpoints.data])
  const kindLabel = (service: string) => t(`admin.kinds.services.${service}.label`, service)

  const entries = useMemo(() => activity.data?.entries ?? [], [activity.data])
  const shown = filterEntries(entries, { failed, rowId, token })
  const modelOptions: SelectMenuOption[] = [{ value: ALL, label: t('admin.activity.allModels') }, ...rows.filter((row) => row.id).map((row) => ({ value: row.id as string, label: rowName(row, kindLabel(row.service)), meta: row.group }))]
  const tokenOptions: SelectMenuOption[] = [{ value: ALL, label: t('admin.activity.allTokens') }, ...tokenNamesOf(entries).map((name) => ({ value: name, label: name }))]
  const unavailable = activity.data === null

  return (
    <section className={styles.screen} aria-labelledby="activity-title">
      <div className={styles.head}>
        <div>
          <h2 id="activity-title" className={styles.title}>{t('admin.activity.title')}</h2>
          <p className={styles.lead}>{t('admin.activity.lead')}</p>
        </div>
        <button type="button" className="ui-icon-button" aria-label={t('admin.common.refresh')} title={t('admin.common.refresh')} onClick={() => setTick((n) => n + 1)}>
          <RefreshCw size={16} aria-hidden="true" />
        </button>
      </div>

      {activity.error && <ErrorNote error={activity.error} />}
      {activity.data === undefined && !activity.error && <p className="ui-loading-note">{t('admin.common.loading')}</p>}

      {unavailable && (
        <div className={`panel ${styles.note}`} role="status">
          <Info size={18} aria-hidden="true" />
          <span>{t('admin.activity.unavailable')}</span>
        </div>
      )}

      {activity.data && (
        <>
          <div className={styles.filters}>
            <label className={styles.check}>
              <input type="checkbox" checked={failed} onChange={(event) => setFailed(event.target.checked)} /> {t('admin.activity.failedOnly')}
            </label>
            <SelectMenu ariaLabel={t('admin.activity.model')} value={rowId} options={modelOptions} onChange={setRowId} />
            <SelectMenu ariaLabel={t('admin.activity.token')} value={token} options={tokenOptions} onChange={setToken} />
          </div>
          {shown.length === 0 ? (
            <p className={`panel ${styles.empty}`}>{t(entries.length === 0 ? 'admin.activity.none' : 'admin.activity.noMatch')}</p>
          ) : (
            <ul className={`panel ${styles.list}`}>
              <li className={`${styles.line} ${styles.header}`} aria-hidden="true">
                <span>{t('admin.activity.columns.at')}</span>
                <span>{t('admin.activity.columns.token')}</span>
                <span>{t('admin.activity.columns.model')}</span>
                <span>{t('admin.activity.columns.result')}</span>
                <span>{t('admin.activity.columns.took')}</span>
                <span>{t('admin.activity.columns.waited')}</span>
              </li>
              {shown.map((entry, index) => {
                const ok = succeeded(entry)
                return (
                  <li key={`${entry.at}-${index}`} className={styles.line}>
                    <span className={styles.at}>{timeText(entry.at, i18n.language)}</span>
                    <span className={`ui-text-ellipsis ${styles.token}`}>{entry.token_name ?? '—'}</span>
                    <span className={styles.model}>
                      <span className="ui-text-ellipsis">{modelNameOf(entry, rows, kindLabel) || '—'}</span>
                      <span className={`ui-text-ellipsis ${styles.sub}`}>{entry.route}</span>
                    </span>
                    <span className={styles.result}>
                      <span className={`${styles.chip} ${ok ? styles.good : styles.bad}`}>{ok ? t('admin.activity.ok') : t('admin.activity.failed', { status: entry.status })}</span>
                      {entry.error && <span className={`${styles.reason}`} title={entry.error.message}>{entry.error.code}</span>}
                    </span>
                    <span className={styles.num} data-label={t('admin.activity.columns.took')}>{latencyText(entry.took_ms)}</span>
                    <span className={styles.num} data-label={t('admin.activity.columns.waited')}>{entry.waited_ms === null ? '—' : latencyText(entry.waited_ms)}</span>
                  </li>
                )
              })}
            </ul>
          )}
          <p className={styles.foot}>{t('admin.activity.foot')}</p>
        </>
      )}
    </section>
  )
}

export default ActivityScreen
