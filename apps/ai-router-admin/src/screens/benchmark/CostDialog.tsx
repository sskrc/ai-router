import { useTranslation } from 'react-i18next'
import { Globe, Hourglass, Play } from 'lucide-react'
import Dialog from '../../components/Dialog'
import type { Costly } from './benchmarkView'
import styles from './CostDialog.module.css'

/**
 * The question before a run that costs: the billed public services and the heavy generations it would measure,
 * named, with what each costs. Nothing starts until it is answered yes.
 */
const CostDialog: React.FC<{ costly: Costly; total: number; busy: boolean; onCancel: () => void; onConfirm: () => void }> = ({ costly, total, busy, onCancel, onConfirm }) => {
  const { t } = useTranslation()
  return (
    <Dialog
      title={t('admin.benchmark.cost.title')}
      onClose={onCancel}
      busy={busy}
      role="alertdialog"
      footer={
        <>
          <button type="button" className="ui-secondary-action" disabled={busy} onClick={onCancel}>{t('admin.benchmark.cost.back')}</button>
          <button type="button" className="ui-primary-action" disabled={busy} aria-busy={busy} onClick={onConfirm}>
            <Play size={14} aria-hidden="true" /> {t('admin.benchmark.cost.go', { count: total })}
          </button>
        </>
      }
    >
      <div className={styles.body}>
        <p className={styles.lead}>{t('admin.benchmark.cost.lead', { count: total })}</p>
        {costly.hosted.length > 0 && (
          <section className={styles.item} aria-labelledby="cost-hosted">
            <h3 id="cost-hosted" className={styles.heading}><Globe size={16} aria-hidden="true" /> {t('admin.benchmark.cost.hosted', { count: costly.hosted.length })}</h3>
            <p className={styles.text}>{t('admin.benchmark.cost.hostedText')}</p>
            <ul className={styles.names}>{costly.hosted.map((row, index) => <li key={`${row.id}|${index}`}>{row.name}</li>)}</ul>
          </section>
        )}
        {costly.heavy.length > 0 && (
          <section className={styles.item} aria-labelledby="cost-heavy">
            <h3 id="cost-heavy" className={styles.heading}><Hourglass size={16} aria-hidden="true" /> {t('admin.benchmark.cost.heavy', { count: costly.heavy.length })}</h3>
            <p className={styles.text}>{t('admin.benchmark.cost.heavyText')}</p>
            <ul className={styles.names}>{costly.heavy.map((row, index) => <li key={`${row.id}|${index}`}>{row.name}</li>)}</ul>
          </section>
        )}
      </div>
    </Dialog>
  )
}

export default CostDialog
