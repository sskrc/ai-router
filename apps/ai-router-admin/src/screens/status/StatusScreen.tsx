import { useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { CircleCheck, CircleHelp, Cpu, PowerOff, RefreshCw, TriangleAlert } from 'lucide-react'
import { errorKey } from '../../components/errorText'
import ProblemNote from '../../components/ProblemNote'
import { KindMark } from '../../kinds/KindMark'
import { hrefOf } from '../../hashTab'
import { REFRESH_EVERY_MS } from '../../refresh'
import { useSession } from '../../SessionContext'
import { bytesText, spanText, timeText } from '../../utils/format'
import UnloadDialog from '../endpoints/editor/UnloadDialog'
import { gpuCardsOf, troublesOf, unchecked, usedShare } from './statusView'
import type { GpuCard, LoadedModel } from './statusView'
import { useStatusData } from './useStatusData'
import type { Source } from './useStatusData'
import styles from './StatusScreen.module.css'

const Vram: React.FC<{ card: GpuCard }> = ({ card }) => {
  const { t } = useTranslation()
  const share = usedShare(card)
  return (
    <div className={styles.vram}>
      {share !== null && (
        <div className={styles.meter} role="meter" aria-label={t('admin.status.gpu.vram')} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(share * 100)}>
          <div className={`${styles.meterFill} ${share > 0.9 ? styles.meterFull : ''}`} style={{ width: `${Math.round(share * 100)}%` }} />
        </div>
      )}
      <span className={styles.sub}>
        {card.vramTotal !== null && card.vramUsed !== null && t('admin.status.gpu.vramOf', { used: bytesText(card.vramUsed), total: bytesText(card.vramTotal) })}
        {card.vramTotal !== null && card.vramUsed === null && t('admin.status.gpu.vramUsedUnknown', { total: bytesText(card.vramTotal) })}
        {card.vramTotal === null && card.vramUsed !== null && t('admin.status.gpu.vramTotalUnknown', { used: bytesText(card.vramUsed) })}
        {card.vramTotal === null && card.vramUsed === null && t('admin.status.gpu.vramUnknown')}
      </span>
    </div>
  )
}

const ModelLine: React.FC<{ model: LoadedModel; now: number; onUnload: (model: LoadedModel) => void }> = ({ model, now, onUnload }) => {
  const { t } = useTranslation()
  return (
    <li className={styles.model}>
      <div className={styles.modelName}>
        <span className={`ui-text-ellipsis ${styles.name}`}>{model.name}</span>
        <span className={styles.sub}>
          {model.since === null ? t('admin.status.gpu.sinceUnknown') : t('admin.status.gpu.since', { span: spanText((now - model.since) / 1000) })}
          {' · '}
          {model.vram === null ? t('admin.status.gpu.sizeUnknown') : bytesText(model.vram)}
        </span>
      </div>
      <span className={`${styles.chip} ${model.yielding ? styles.toneWarn : model.inUse ? styles.toneGood : styles.toneQuiet}`}>
        {t(model.yielding ? 'admin.status.gpu.yielding' : model.inUse ? 'admin.status.gpu.inUse' : 'admin.status.gpu.idle')}
      </span>
      {model.rowId && model.unloadable && (
        <button type="button" className="ui-outline-action" onClick={() => onUnload(model)}>
          <PowerOff size={14} aria-hidden="true" /> {t('admin.status.gpu.unload')}
        </button>
      )}
    </li>
  )
}

const Gpu: React.FC<{ card: GpuCard; now: number; onUnload: (model: LoadedModel) => void }> = ({ card, now, onUnload }) => {
  const { t } = useTranslation()
  const headId = `gpu-${card.id}`
  return (
    <article className={`panel ${styles.gpu}`} aria-labelledby={headId}>
      <header className={styles.gpuHead}>
        <h4 id={headId} className={styles.gpuName}><Cpu size={16} aria-hidden="true" /> <span className="ui-text-ellipsis">{card.name}</span></h4>
        {card.name !== card.group && <span className={styles.sub}>{card.group}</span>}
      </header>
      <Vram card={card} />
      <h5 className={styles.subheading}>{t('admin.status.gpu.loaded')}</h5>
      {card.loaded.length === 0 ? <p className={styles.none}>{t('admin.status.gpu.noModels')}</p> : <ul className={styles.list}>{card.loaded.map((model) => <ModelLine key={model.key} model={model} now={now} onUnload={onUnload} />)}</ul>}
      <p className={`${styles.waiting} ${card.waiting > 0 ? styles.toneWarn : ''}`}>
        {card.waiting > 0 ? <TriangleAlert size={14} aria-hidden="true" /> : null}
        {t(card.waiting > 0 ? 'admin.status.gpu.waiting' : 'admin.status.gpu.noWaiting', { count: card.waiting })}
      </p>
    </article>
  )
}

/** One line per source whose latest ask failed, with what it said. */
const Failures: React.FC<{ failed: { name: string; source: Source<unknown> }[]; language: string }> = ({ failed, language }) => {
  const { t } = useTranslation()
  return (
    <div className={styles.failure} role="alert">
      <TriangleAlert size={18} aria-hidden="true" className={styles.failureIcon} />
      <div className={styles.failureText}>
        <strong>{t('admin.status.failedTitle')}</strong>
        <ul>
          {failed.map(({ name, source }) => (
            <li key={name}>
              {t(`admin.status.sources.${name}`)}: {source.error ? t(errorKey(source.error)) : ''}{' '}
              {source.at === undefined ? t('admin.status.failedNone') : t('admin.status.failedShowing', { time: timeText(source.at, language) })}
            </li>
          ))}
        </ul>
      </div>
    </div>
  )
}

/**
 * The first screen: what is wrong now, and what is on each GPU. "What is wrong" is the servers that do not answer, each
 * with why and what to do (or the one line that all runs); a GPU is a card with its memory (not known is said, not
 * drawn as 0), the models loaded on it with how long and whether in use, "unload", and how many requests wait. It asks
 * on one beat, and works from the arbiter where the router has no GPU call yet.
 */
const StatusScreen: React.FC = () => {
  const { t, i18n } = useTranslation()
  const { api } = useSession()
  const { endpoints, arbiter, gpus, updatedAt, refreshing, refresh } = useStatusData(api)
  const [unloading, setUnloading] = useState<LoadedModel>()

  const rows = useMemo(() => endpoints.data?.rows ?? [], [endpoints.data])
  const statuses = useMemo(() => endpoints.data?.status ?? [], [endpoints.data])
  const kindLabel = (service: string) => t(`admin.kinds.services.${service}.label`, service)
  const troubles = troublesOf(rows, statuses, kindLabel)
  const cards = endpoints.data ? gpuCardsOf(gpus.data, arbiter.data, rows, statuses, kindLabel) : []
  const failed = [
    { name: 'endpoints', source: endpoints as Source<unknown> },
    { name: 'arbiter', source: arbiter as Source<unknown> },
    { name: 'gpus', source: gpus as Source<unknown> },
  ].filter(({ source }) => source.error)
  const loadingFirst = !endpoints.data && failed.length === 0
  const now = updatedAt ?? 0

  return (
    <section className={styles.screen} aria-labelledby="status-title">
      <header className={styles.head}>
        <div>
          <h2 id="status-title" className={styles.title}>{t('admin.status.title')}</h2>
          <p className={styles.lead}>{t('admin.status.lead')}</p>
        </div>
        <div className={styles.refresh}>
          <span className={styles.updated} aria-live="polite">
            {updatedAt === undefined ? t('admin.status.notUpdated') : t('admin.status.updatedAt', { time: timeText(updatedAt, i18n.language) })}
          </span>
          <span className={styles.sub}>{t('admin.status.every', { seconds: REFRESH_EVERY_MS / 1000 })}</span>
          <button type="button" className="ui-outline-action" disabled={refreshing} aria-busy={refreshing} onClick={refresh}>
            <RefreshCw size={16} aria-hidden="true" className={refreshing ? styles.spin : undefined} /> {t(refreshing ? 'admin.status.refreshing' : 'admin.status.refreshNow')}
          </button>
        </div>
      </header>

      {failed.length > 0 && <Failures failed={failed} language={i18n.language} />}
      {loadingFirst && <p className="ui-loading-note">{t('admin.common.loading')}</p>}

      {endpoints.data && (
        <>
          <section className={styles.section} aria-labelledby="status-troubles">
            <h3 id="status-troubles" className={styles.sectionTitle}>{t('admin.status.troubles.title')}</h3>
            {rows.length === 0 ? (
              <div className={`panel ${styles.calm} ${styles.toneQuiet}`}>
                <CircleHelp size={22} aria-hidden="true" className={styles.calmIcon} />
                <span>{t('admin.status.troubles.empty')}</span>
                <a className="ui-primary-action" href={hrefOf('models')}>{t('admin.status.troubles.add')}</a>
              </div>
            ) : troubles.length > 0 ? (
              <ul className={`panel ${styles.troubles}`}>
                {troubles.map((trouble) => (
                  <li key={trouble.id} className={styles.trouble}>
                    <div className={styles.troubleHead}>
                      <KindMark service={trouble.service} size={16} />
                      <span className={`ui-text-ellipsis ${styles.name}`}>{trouble.name}</span>
                      <a className={styles.open} href={hrefOf('models')}>{t('admin.status.troubles.open')}</a>
                    </div>
                    <ProblemNote problem={trouble.problem} host={trouble.host} kind={kindLabel(trouble.service)} model={trouble.model} />
                  </li>
                ))}
              </ul>
            ) : unchecked(rows, statuses) ? (
              <div className={`panel ${styles.calm} ${styles.toneQuiet}`}>
                <CircleHelp size={22} aria-hidden="true" className={styles.calmIcon} />
                <span>{t('admin.status.troubles.checking')}</span>
              </div>
            ) : (
              <div className={`panel ${styles.calm} ${styles.toneGood}`} role="status">
                <CircleCheck size={22} aria-hidden="true" className={styles.calmIcon} />
                <span>{t('admin.status.troubles.none')}</span>
              </div>
            )}
          </section>

          <section className={styles.section} aria-labelledby="status-gpus">
            <h3 id="status-gpus" className={styles.sectionTitle}>{t('admin.status.gpus.title')}</h3>
            {cards.length === 0 ? <p className={`panel ${styles.empty}`}>{t('admin.status.gpus.none')}</p> : <div className={styles.gpus}>{cards.map((card) => <Gpu key={card.id} card={card} now={now} onUnload={setUnloading} />)}</div>}
          </section>
        </>
      )}

      {unloading?.rowId && (
        <UnloadDialog
          api={api}
          rowId={unloading.rowId}
          name={unloading.name}
          onClose={(asked) => {
            setUnloading(undefined)
            if (asked) refresh()
          }}
        />
      )}
    </section>
  )
}

export default StatusScreen
