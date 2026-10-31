import { useCallback, useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Cpu, Gauge } from 'lucide-react'
import type { GpuGroupSnapshot } from '@rag-web/types/arbiter.generated'
import type { ArbiterAnswer, TokensAnswer } from '../../api/types'
import ErrorNote from '../../components/ErrorNote'
import { useLoad } from '../../components/useLoad'
import { useSession } from '../../SessionContext'
import { bytesText, spanText, tokenNameOf } from './arbiterView'
import styles from './ArbiterScreen.module.css'

/** How often the arbiter is asked again. */
const EVERY_MS = 3000

const Group: React.FC<{ group: GpuGroupSnapshot }> = ({ group }) => {
  const { t } = useTranslation()
  return (
    <article className={`glass ${styles.group}`} aria-labelledby={`group-${group.group}`}>
      <header className={styles.groupHead}>
        <h3 id={`group-${group.group}`} className={styles.groupName}><Cpu size={16} aria-hidden="true" /> {group.group}</h3>
        <dl className={styles.facts}>
          <div><dt>{t('admin.arbiter.budget')}</dt><dd>{group.budget === null ? t('admin.arbiter.unknown') : bytesText(group.budget)}</dd></div>
          <div><dt>{t('admin.arbiter.holder')}</dt><dd>{group.holder ? t('admin.arbiter.heldBy', { holder: group.holder.holder, class: t(`admin.policy.classes.${group.holder.class}.label`) }) : t('admin.arbiter.free')}</dd></div>
          <div><dt>{t('admin.arbiter.waiting')}</dt><dd>{group.waiting + group.model_waiting}</dd></div>
        </dl>
      </header>
      {group.models.length === 0 ? (
        <p className={styles.none}>{t('admin.arbiter.noModels')}</p>
      ) : (
        <div className={styles.scroll}>
          <table className={styles.table}>
            <thead>
              <tr>
                <th scope="col">{t('admin.arbiter.model')}</th>
                <th scope="col">{t('admin.arbiter.users')}</th>
                <th scope="col">{t('admin.arbiter.size')}</th>
                <th scope="col">{t('admin.arbiter.state')}</th>
              </tr>
            </thead>
            <tbody>
              {group.models.map((model) => (
                <tr key={`${model.service}|${model.model}`}>
                  <th scope="row">{model.service}{model.model ? ` · ${model.model}` : ''}</th>
                  <td>{model.users}</td>
                  <td>{model.size === null ? '—' : bytesText(model.size)}</td>
                  <td>
                    {model.resident && <span className={styles.chip}>{t('admin.arbiter.resident')}</span>}
                    {model.yield_requested && <span className={`${styles.chip} ${styles.chipWarn}`}>{t('admin.arbiter.yieldRequested')}</span>}
                    {!model.resident && !model.yield_requested && (model.users > 0 ? t('admin.arbiter.inUse') : t('admin.arbiter.idle', { span: spanText(model.idle_seconds ?? 0) }))}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </article>
  )
}

/**
 * What the GPU arbiter holds right now (`GET /admin/arbiter`): each group with
 * its models and who uses them, the windows that let a token's background work
 * run, and the demands waiting for one. Asked again every few seconds.
 */
const ArbiterScreen: React.FC = () => {
  const { t } = useTranslation()
  const { api } = useSession()
  const [tick, setTick] = useState(0)
  useEffect(() => {
    const every = setInterval(() => setTick((n) => n + 1), EVERY_MS)
    return () => clearInterval(every)
  }, [])
  const { data, error } = useLoad<ArbiterAnswer>(useCallback((signal: AbortSignal) => api.arbiter(signal), [api]), tick)
  // The names of the tokens, asked once: a window names its token by id.
  const names = useLoad<TokensAnswer>(useCallback((signal: AbortSignal) => api.tokens(signal), [api]))
  const tokens = names.data?.tokens

  return (
    <section className={styles.screen} aria-labelledby="arbiter-title">
      <div>
        <h2 id="arbiter-title" className={styles.title}><Gauge size={22} aria-hidden="true" /> {t('admin.arbiter.title')}</h2>
        <p className={styles.lead}>{t('admin.arbiter.lead')}</p>
      </div>

      {error && <ErrorNote error={error} />}
      {!data && !error && <p className="ui-loading-note">{t('admin.common.loading')}</p>}

      {data && (
        <>
          <div className={styles.groups}>
            {data.gpu.length === 0 && <p className={styles.none}>{t('admin.arbiter.noGroups')}</p>}
            {data.gpu.map((group) => <Group key={group.group} group={group} />)}
          </div>

          <h3 className={styles.heading}>{t('admin.arbiter.windows')}</h3>
          {data.windows.length === 0 ? (
            <p className={styles.none}>{t('admin.arbiter.noWindows')}</p>
          ) : (
            <div className={`glass ${styles.scroll}`}>
              <table className={styles.table}>
                <thead>
                  <tr>
                    <th scope="col">{t('admin.arbiter.token')}</th>
                    <th scope="col">{t('admin.arbiter.row')}</th>
                    <th scope="col">{t('admin.arbiter.pending')}</th>
                    <th scope="col">{t('admin.arbiter.inFlight')}</th>
                    <th scope="col">{t('admin.arbiter.age')}</th>
                    <th scope="col">{t('admin.arbiter.state')}</th>
                  </tr>
                </thead>
                <tbody>
                  {data.windows.map((window) => (
                    <tr key={window.id}>
                      <th scope="row">{tokenNameOf(tokens, window.token)}</th>
                      <td>{window.row}</td>
                      <td>{window.pending}</td>
                      <td>{window.in_flight} / {window.max_in_flight}</td>
                      <td>{spanText(window.age_seconds)}</td>
                      <td>{window.yielding ? <span className={`${styles.chip} ${styles.chipWarn}`}>{t(`admin.arbiter.yielding.${window.yielding}`)}</span> : t('admin.arbiter.renewsIn', { span: spanText(window.expires_in_seconds) })}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}

          <h3 className={styles.heading}>{t('admin.arbiter.demands')}</h3>
          {data.demands.length === 0 ? (
            <p className={styles.none}>{t('admin.arbiter.noDemands')}</p>
          ) : (
            <div className={`glass ${styles.scroll}`}>
              <table className={styles.table}>
                <thead>
                  <tr>
                    <th scope="col">{t('admin.arbiter.token')}</th>
                    <th scope="col">{t('admin.arbiter.row')}</th>
                    <th scope="col">{t('admin.arbiter.pending')}</th>
                    <th scope="col">{t('admin.arbiter.oldest')}</th>
                    <th scope="col">{t('admin.arbiter.seen')}</th>
                  </tr>
                </thead>
                <tbody>
                  {data.demands.map((demand) => (
                    <tr key={`${demand.token}|${demand.row}`}>
                      <th scope="row">{tokenNameOf(tokens, demand.token)}</th>
                      <td>{demand.row}</td>
                      <td>{demand.pending}</td>
                      <td>{spanText(demand.oldest_age_seconds)}</td>
                      <td>{t('admin.arbiter.ago', { span: spanText(demand.seen_seconds_ago) })}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </>
      )}
    </section>
  )
}

export default ArbiterScreen
