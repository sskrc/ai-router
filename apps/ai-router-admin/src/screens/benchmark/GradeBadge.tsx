import { useTranslation } from 'react-i18next'
import { CircleDashed, CircleX, Loader, MinusCircle } from 'lucide-react'
import styles from './GradeBadge.module.css'

/** What a badge says: a step (A best), a number the kind has no steps for, a failure, a row left out, one not measured, one measuring now. */
export type BadgeKind = 'A' | 'B' | 'C' | 'D' | 'none' | 'failed' | 'skipped' | 'unmeasured' | 'measuring'

const TONES: Record<BadgeKind, string> = {
  A: styles.toneA,
  B: styles.toneB,
  C: styles.toneC,
  D: styles.toneD,
  none: styles.toneQuiet,
  failed: styles.toneFailed,
  skipped: styles.toneQuiet,
  unmeasured: styles.toneUnmeasured,
  measuring: styles.toneMeasuring,
}

/**
 * The step of a row, never by colour alone: a step is its letter and its word ("A  Very fast"), a failure has its
 * cross and "Could not measure", a row not measured yet has a dashed outline and "Not measured". `count` puts a
 * number after it (the dashboard's tally).
 */
const GradeBadge: React.FC<{ kind: BadgeKind; title?: string; count?: number }> = ({ kind, title, count }) => {
  const { t } = useTranslation()
  const word = t(`admin.benchmark.badge.${kind}`)
  return (
    <span className={`${styles.badge} ${TONES[kind]}`} title={title}>
      {(kind === 'A' || kind === 'B' || kind === 'C' || kind === 'D') && <b className={styles.letter}>{kind}</b>}
      {kind === 'failed' && <CircleX size={14} aria-hidden="true" />}
      {kind === 'unmeasured' && <CircleDashed size={14} aria-hidden="true" />}
      {kind === 'skipped' && <MinusCircle size={14} aria-hidden="true" />}
      {kind === 'measuring' && <Loader size={14} aria-hidden="true" className={styles.spin} />}
      <span>{word}</span>
      {count !== undefined && <span className={styles.count}>{count}</span>}
    </span>
  )
}

export default GradeBadge
