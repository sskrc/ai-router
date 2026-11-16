import { useMemo } from 'react'
import { useTranslation } from 'react-i18next'
import { CircleAlert, CircleCheck, CircleHelp, CircleX, Cpu, Gauge, KeyRound, Network, RefreshCw, TriangleAlert } from 'lucide-react'
import type { LucideIcon } from 'lucide-react'
import { CATEGORY_ICONS } from '../../kinds/catalog'
import { KindMark, PlaceTag } from '../../kinds/KindMark'
import { hrefOf } from '../../hashTab'
import DocLink from '../docs/DocLink'
import { errorKey } from '../../components/errorText'
import { REFRESH_EVERY_MS } from '../../refresh'
import { useSession } from '../../SessionContext'
import BenchmarkSummary from '../benchmark/BenchmarkSummary'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import { blocksOf, countsOf, gpuTotalsOf, gpuViewsOf, healthOf, itemsOf, takenShare, tokenCountsOf } from './dashboardView'
import type { BackendItem, GpuModel, GpuView, Health } from './dashboardView'
import { bytesText, latencyText, spanText, timeText } from './format'
import { useDashboardData } from './useDashboardData'
import type { Source } from './useDashboardData'
import styles from './DashboardScreen.module.css'

const HEALTH_ICONS: Record<Health | 'unknown', LucideIcon> = {
  empty: CircleHelp,
  checking: CircleHelp,
  unknown: CircleHelp,
  ok: CircleCheck,
  some_down: CircleAlert,
  all_down: CircleX,
}

const HEALTH_TONES: Record<Health | 'unknown', string> = {
  empty: styles.toneQuiet,
  checking: styles.toneQuiet,
  unknown: styles.toneQuiet,
  ok: styles.toneGood,
  some_down: styles.toneWarn,
  all_down: styles.toneBad,
}

const LIVENESS_TONES: Record<BackendItem['liveness'], string> = { up: styles.toneGood, down: styles.toneBad, unknown: styles.toneQuiet }

const Tile: React.FC<{ label: string; value: React.ReactNode; hint?: React.ReactNode; href?: string }> = ({ label, value, hint, href }) => {
  const body = (
    <>
      <span className={styles.tileLabel}>{label}</span>
      <span className={styles.tileValue}>{value}</span>
      {hint && <span className={styles.tileHint}>{hint}</span>}
    </>
  )
  return href ? <a className={`panel ${styles.tile} ${styles.tileLink}`} href={href}>{body}</a> : <div className={`panel ${styles.tile}`}>{body}</div>
}

const BackendLine: React.FC<{ item: BackendItem; kindLabel: string }> = ({ item, kindLabel }) => {
  const { t } = useTranslation()
  return (
    <li className={styles.backend}>
      <span className={styles.backendIcon}><KindMark service={item.service} size={18} /></span>
      <div className={styles.backendName}>
        <span className={`ui-text-ellipsis ${styles.name}`}>{item.name}</span>
        <span className={`ui-text-ellipsis ${styles.sub}`}>{item.name === kindLabel ? item.group : `${kindLabel} · ${item.group}`}</span>
      </div>
      <span className={`${styles.liveness} ${LIVENESS_TONES[item.liveness]}`}>
        <span className={styles.dot} aria-hidden="true" />
        {t(`rowEditor.status.liveness.${item.liveness}`)}
      </span>
      <span className={styles.meta}>
        <span className={styles.latency}>{item.latencyMs === null ? '—' : latencyText(item.latencyMs)}</span>
        <PlaceTag place={item.reach} />
      </span>
      {item.liveness === 'down' && item.error && <code className={styles.error}>{item.error}</code>}
    </li>
  )
}

const ModelLine: React.FC<{ model: GpuModel }> = ({ model }) => {
  const { t } = useTranslation()
  return (
    <li className={styles.model}>
      <span className={`ui-text-ellipsis ${styles.name}`}>{model.name}</span>
      <span className={styles.sub}>{model.size === null ? '—' : bytesText(model.size)}</span>
      <span className={`${styles.chip} ${model.state === 'in_use' ? styles.toneGood : model.state === 'yielding' ? styles.toneWarn : styles.toneQuiet}`}>
        {model.state === 'in_use' && t('admin.dashboard.gpu.modelState.in_use', { count: model.users })}
        {model.state === 'yielding' && t('admin.dashboard.gpu.modelState.yielding')}
        {model.state === 'idle' && t('admin.dashboard.gpu.modelState.idle', { span: spanText(model.idleSeconds ?? 0) })}
      </span>
    </li>
  )
}

const GpuCard: React.FC<{ view: GpuView }> = ({ view }) => {
  const { t } = useTranslation()
  const share = takenShare(view)
  const quiet = view.permits.length === 0 && view.permitWaits.length === 0 && view.waitingForModel === 0 && view.models.every((model) => model.state === 'idle')
  return (
    <article className={`panel ${styles.gpu}`} aria-labelledby={`gpu-${view.group}`}>
      <header className={styles.gpuHead}>
        <h4 id={`gpu-${view.group}`} className={styles.gpuName}><Cpu size={16} aria-hidden="true" /> {view.group}</h4>
        <span className={styles.sub}>
          {view.budget === null
            ? t('admin.dashboard.gpu.memoryUnknown', { taken: bytesText(view.taken) })
            : t('admin.dashboard.gpu.memory', { taken: bytesText(view.taken), room: bytesText(view.budget) })}
        </span>
      </header>
      {share !== null && (
        <div className={styles.meter} role="meter" aria-label={t('admin.dashboard.gpu.memoryLabel')} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(share * 100)}>
          <div className={`${styles.meterFill} ${share > 0.9 ? styles.meterFull : ''}`} style={{ width: `${Math.round(share * 100)}%` }} />
        </div>
      )}

      <h5 className={styles.subheading}>{t('admin.dashboard.gpu.models')}</h5>
      {view.models.length === 0 ? <p className={styles.none}>{t('admin.dashboard.gpu.noModels')}</p> : <ul className={styles.list}>{view.models.map((model, index) => <ModelLine key={`${model.name}|${index}`} model={model} />)}</ul>}

      <h5 className={styles.subheading}>{t('admin.dashboard.gpu.activity')}</h5>
      {quiet && <p className={styles.none}>{t('admin.dashboard.gpu.quiet')}</p>}
      {view.waitingForModel > 0 && <p className={styles.note}><TriangleAlert size={14} aria-hidden="true" /> {t('admin.dashboard.gpu.waitingForModel', { count: view.waitingForModel })}</p>}
      {view.permits.length > 0 && (
        <>
          <h6 className={styles.minor}>{t('admin.dashboard.permits.title')}</h6>
          <ul className={styles.list}>
            {view.permits.map((permit) => (
              <li key={permit.id} className={styles.activity}>
                <span className={styles.who}>{t('admin.dashboard.permits.who', { token: permit.tokenName, backend: permit.backend })}</span>
                <span className={styles.facts}>
                  <span>{t('admin.dashboard.permits.running', { running: permit.inFlight, max: permit.maxInFlight })}</span>
                  <span>{t('admin.dashboard.permits.unsent', { count: permit.pending })}</span>
                  <span>{t('admin.dashboard.permits.since', { span: spanText(permit.ageSeconds) })}</span>
                  {permit.yielding ? (
                    <span className={`${styles.chip} ${styles.toneWarn}`}>{t(`admin.dashboard.permits.yielding.${permit.yielding}`)}</span>
                  ) : (
                    <span>{t('admin.dashboard.permits.expires', { span: spanText(permit.expiresInSeconds) })}</span>
                  )}
                </span>
              </li>
            ))}
          </ul>
        </>
      )}
      {view.permitWaits.length > 0 && (
        <>
          <h6 className={styles.minor}>{t('admin.dashboard.permitWaits.title')}</h6>
          <ul className={styles.list}>
            {view.permitWaits.map((wait) => (
              <li key={`${wait.tokenName}|${wait.backend}`} className={styles.activity}>
                <span className={styles.who}>{t('admin.dashboard.permits.who', { token: wait.tokenName, backend: wait.backend })}</span>
                <span className={styles.facts}>
                  <span>{t('admin.dashboard.permits.unsent', { count: wait.pending })}</span>
                  <span>{t('admin.dashboard.permitWaits.oldest', { span: spanText(wait.oldestSeconds) })}</span>
                  <span>{t('admin.dashboard.permitWaits.seen', { span: spanText(wait.seenSecondsAgo) })}</span>
                </span>
              </li>
            ))}
          </ul>
        </>
      )}
    </article>
  )
}

/** One line per source whose latest ask failed, with what it said and which answer is still shown. */
const Failures: React.FC<{ failed: { name: string; source: Source<unknown> }[]; language: string }> = ({ failed, language }) => {
  const { t } = useTranslation()
  return (
  <div className={styles.failure} role="alert">
    <TriangleAlert size={18} aria-hidden="true" className={styles.failureIcon} />
    <div className={styles.failureText}>
      <strong>{t('admin.dashboard.failedTitle')}</strong>
      <ul>
        {failed.map(({ name, source }) => (
          <li key={name}>
            {t(`admin.dashboard.sources.${name}`)}: {source.error ? t(errorKey(source.error)) : ''}{' '}
            {source.at === undefined ? t('admin.dashboard.failedNone') : t('admin.dashboard.failedShowing', { time: timeText(source.at, language) })}
          </li>
        ))}
      </ul>
    </div>
  </div>
  )
}

/**
 * The first screen: how the whole stands at a glance. Whether the backends are up, by what they are for with
 * the ones down first; what is on each GPU, who is using it and what waits; how many tokens work. It is made of
 * what the three admin answers already hold (the backends' state, the arbiter, the tokens) and asks them
 * together on one beat, with the time of the last answer and a button to ask now.
 */
const DashboardScreen: React.FC = () => {
  const { t, i18n } = useTranslation()
  const { api } = useSession()
  const { endpoints, arbiter, tokens, benchmarks, updatedAt, refreshing, refresh } = useDashboardData(api)

  const rows: readonly AiEndpoint[] = useMemo(() => endpoints.data?.rows ?? [], [endpoints.data])
  const kindLabel = (service: string) => t(`admin.kinds.services.${service}.label`, service)
  const items = itemsOf(rows, endpoints.data?.status ?? [], kindLabel)
  const counts = countsOf(items)
  const health: Health | 'unknown' = endpoints.data ? healthOf(counts) : 'unknown'
  const HealthIcon = HEALTH_ICONS[health]
  const blocks = blocksOf(items)
  const gpus = arbiter.data ? gpuViewsOf(arbiter.data, tokens.data?.tokens, rows, kindLabel) : []
  const totals = gpuTotalsOf(gpus)
  const tokenCounts = tokenCountsOf(tokens.data?.tokens ?? [])
  const failed = [
    { name: 'endpoints', source: endpoints as Source<unknown> },
    { name: 'arbiter', source: arbiter as Source<unknown> },
    { name: 'tokens', source: tokens as Source<unknown> },
    { name: 'benchmarks', source: benchmarks as Source<unknown> },
  ].filter(({ source }) => source.error)
  const loadingFirst = !endpoints.data && !arbiter.data && !tokens.data && !benchmarks.data && failed.length === 0

  return (
    <section className={styles.screen} aria-labelledby="dashboard-title">
      <header className={styles.head}>
        <div>
          <h2 id="dashboard-title" className={styles.title}>{t('admin.dashboard.title')}</h2>
          <p className={styles.lead}>{t('admin.dashboard.lead')}</p>
        </div>
        <div className={styles.refresh}>
          <span className={styles.updated} aria-live="polite">
            {updatedAt === undefined ? t('admin.dashboard.notUpdated') : t('admin.dashboard.updatedAt', { time: timeText(updatedAt, i18n.language) })}
          </span>
          <span className={styles.sub}>{t('admin.dashboard.every', { seconds: REFRESH_EVERY_MS / 1000 })}</span>
          <button type="button" className="ui-outline-action" disabled={refreshing} aria-busy={refreshing} onClick={refresh}>
            <RefreshCw size={16} aria-hidden="true" className={refreshing ? styles.spin : undefined} /> {t(refreshing ? 'admin.dashboard.refreshing' : 'admin.dashboard.refreshNow')}
          </button>
        </div>
      </header>

      {failed.length > 0 && <Failures failed={failed} language={i18n.language} />}
      {loadingFirst && <p className="ui-loading-note">{t('admin.common.loading')}</p>}

      {(endpoints.data || arbiter.data || tokens.data) && (
        <>
          <div className={`panel ${styles.health} ${HEALTH_TONES[health]}`} role="status">
            <HealthIcon size={32} aria-hidden="true" className={styles.healthIcon} />
            <div>
              <p className={styles.healthTitle}>{t(`admin.dashboard.health.${health}.title`, { down: counts.down })}</p>
              <p className={styles.healthDetail}>{t(`admin.dashboard.health.${health}.detail`, { up: counts.up, down: counts.down, unknown: counts.unknown })}</p>
            </div>
            {health === 'empty' && <a className="ui-primary-action" href={hrefOf('endpoints')}>{t('admin.dashboard.backends.manage')}</a>}
          </div>

          <div className={styles.tiles}>
            <Tile label={t('admin.dashboard.tiles.backends')} value={endpoints.data ? `${counts.up} / ${counts.total}` : '—'} hint={endpoints.data ? t('admin.dashboard.tiles.backendsHint', { down: counts.down, unknown: counts.unknown }) : undefined} href={hrefOf('endpoints')} />
            <Tile label={t('admin.dashboard.tiles.models')} value={arbiter.data ? totals.loaded : '—'} hint={arbiter.data ? t('admin.dashboard.tiles.modelsHint', { count: totals.inUse }) : undefined} />
            <Tile label={t('admin.dashboard.tiles.waiting')} value={arbiter.data ? totals.waiting : '—'} hint={t('admin.dashboard.tiles.waitingHint')} />
            <Tile label={t('admin.dashboard.tiles.tokens')} value={tokens.data ? tokenCounts.active : '—'} hint={tokens.data ? t('admin.dashboard.tiles.tokensHint', { count: tokenCounts.admin }) : undefined} href={hrefOf('tokens')} />
          </div>

          {endpoints.data && (
            <section className={styles.section} aria-labelledby="dashboard-backends">
              <div className={styles.sectionHead}>
                <h3 id="dashboard-backends" className={styles.sectionTitle}><Network size={18} aria-hidden="true" /> {t('admin.dashboard.backends.title')}</h3>
                <span className={styles.sub}>
                  {endpoints.data.checked_at ? t('admin.dashboard.backends.checked', { time: timeText(endpoints.data.checked_at, i18n.language) }) : t('admin.dashboard.backends.notChecked')}
                </span>
              </div>
              {blocks.length === 0 ? (
                <p className={`panel ${styles.empty}`}>{t('admin.dashboard.backends.empty')}</p>
              ) : (
                <div className={styles.blocks}>
                  {blocks.map((block) => {
                    const Icon = CATEGORY_ICONS[block.category]
                    return (
                      <article key={block.category} className={`panel ${styles.block}`} aria-labelledby={`dashboard-cat-${block.category}`}>
                        <header className={styles.blockHead}>
                          <h4 id={`dashboard-cat-${block.category}`} className={styles.blockTitle}>
                            <span className={styles.blockIcon}><Icon size={18} aria-hidden="true" /></span>
                            {t(`admin.kinds.categories.${block.category}.label`)}
                          </h4>
                          <span className={`${styles.chip} ${block.counts.down > 0 ? styles.toneBad : block.counts.up === block.counts.total ? styles.toneGood : styles.toneQuiet}`}>
                            {t('admin.dashboard.backends.running', { up: block.counts.up, total: block.counts.total })}
                          </span>
                        </header>
                        <ul className={styles.list}>
                          {block.items.map((item) => <BackendLine key={item.id} item={item} kindLabel={kindLabel(item.service)} />)}
                        </ul>
                        <p className={styles.specs}>
                          {t('admin.dashboard.backends.specs')}
                          {[...new Set(block.items.map((item) => item.service))].map((service) => (
                            <DocLink key={service} service={service} className={styles.specLink}>{kindLabel(service)}</DocLink>
                          ))}
                        </p>
                      </article>
                    )
                  })}
                </div>
              )}
            </section>
          )}

          {benchmarks.data && endpoints.data && (
            <section className={styles.section} aria-labelledby="dashboard-benchmark">
              <div className={styles.sectionHead}>
                <h3 id="dashboard-benchmark" className={styles.sectionTitle}><Gauge size={18} aria-hidden="true" /> {t('admin.dashboard.benchmark.title')}</h3>
                <span className={styles.sub}>{t('admin.dashboard.benchmark.lead')}</span>
              </div>
              <BenchmarkSummary rows={rows} statuses={endpoints.data.status} answer={benchmarks.data} answeredAt={benchmarks.at ?? 0} />
            </section>
          )}

          {arbiter.data && (
            <section className={styles.section} aria-labelledby="dashboard-gpu">
              <div className={styles.sectionHead}>
                <h3 id="dashboard-gpu" className={styles.sectionTitle}><Cpu size={18} aria-hidden="true" /> {t('admin.dashboard.gpu.title')}</h3>
                <span className={styles.sub}>{t('admin.dashboard.gpu.lead')}</span>
              </div>
              {gpus.length === 0 ? <p className={`panel ${styles.empty}`}>{t('admin.dashboard.gpu.none')}</p> : <div className={styles.gpus}>{gpus.map((view) => <GpuCard key={view.group} view={view} />)}</div>}
              <p className={styles.explain}>{t('admin.dashboard.permits.explain')}</p>
            </section>
          )}

          {tokens.data && (
            <section className={styles.section} aria-labelledby="dashboard-tokens">
              <div className={styles.sectionHead}>
                <h3 id="dashboard-tokens" className={styles.sectionTitle}><KeyRound size={18} aria-hidden="true" /> {t('admin.dashboard.tokens.title')}</h3>
              </div>
              <div className={`panel ${styles.tokens}`}>
                <span>{t('admin.dashboard.tokens.summary', { active: tokenCounts.active, revoked: tokenCounts.revoked })}</span>
                <a className="ui-secondary-action" href={hrefOf('tokens')}>{t('admin.dashboard.tokens.manage')}</a>
              </div>
            </section>
          )}
        </>
      )}
    </section>
  )
}

export default DashboardScreen
