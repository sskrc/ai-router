import { useTranslation } from 'react-i18next'
import { CATEGORY_ICONS, kindsByCategory } from './catalog'
import { KindPlaces } from './KindMark'
import Dialog from '../components/Dialog'
import styles from './KindPicker.module.css'

/**
 * The kinds of backend to choose from, filed by what they are for: a heading for each purpose with a card for
 * each kind under it (its icon, its name, one line on what it does, and where it runs). The list is never one
 * flat menu: the purposes are the way to find the kind. `current` is marked when the picker changes a
 * backend's kind.
 */
const KindPicker: React.FC<{ current?: string; onPick: (service: string) => void }> = ({ current, onPick }) => {
  const { t } = useTranslation()
  return (
    <div className={styles.picker}>
      {kindsByCategory().map(({ category, kinds }) => {
        const CategoryIcon = CATEGORY_ICONS[category]
        const headingId = `kind-category-${category}`
        return (
          <section key={category} className={styles.category} aria-labelledby={headingId}>
            <h3 id={headingId} className={styles.heading}>
              <CategoryIcon size={18} aria-hidden="true" />
              <span>{t(`admin.kinds.categories.${category}.label`)}</span>
              <span className={styles.headingMeta}>{t(`admin.kinds.categories.${category}.meta`)}</span>
            </h3>
            <div className={styles.cards}>
              {kinds.map((kind) => {
                const Icon = kind.icon
                return (
                  <button key={kind.service} type="button" className={`${styles.card} ${current === kind.service ? styles.current : ''}`} aria-pressed={current === kind.service} onClick={() => onPick(kind.service)}>
                    <span className={styles.cardIcon}><Icon size={22} aria-hidden="true" /></span>
                    <span className={styles.cardText}>
                      <span className={styles.cardName}>{t(`admin.kinds.services.${kind.service}.label`)}</span>
                      <span className={styles.cardMeta}>{t(`admin.kinds.services.${kind.service}.meta`)}</span>
                      <KindPlaces places={kind.places} />
                    </span>
                  </button>
                )
              })}
            </div>
          </section>
        )
      })}
    </div>
  )
}

/** The picker in a dialog: what the add button and the change-kind button open. */
export const KindPickerDialog: React.FC<{ title: string; current?: string; onPick: (service: string) => void; onClose: () => void }> = ({ title, current, onPick, onClose }) => {
  const { t } = useTranslation()
  return (
    <Dialog wide title={title} onClose={onClose} footer={<button type="button" className="ui-secondary-action" onClick={onClose}>{t('admin.common.cancel')}</button>}>
      <KindPicker current={current} onPick={onPick} />
    </Dialog>
  )
}

export default KindPicker
