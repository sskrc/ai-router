import { useId } from 'react'
import { useTranslation } from 'react-i18next'
import styles from './ModelChoice.module.css'

/** One thing a token may be allowed to use: a model (a row of the table) or a model set. */
export interface Choice {
  id: string
  label: string
  meta: string
  set: boolean
}

/**
 * Which models a token may use: all of them, or the ones checked. The candidates are the models the router has and its
 * model sets; a name the token holds that no candidate has (a model that was removed) stays in the list, marked, so
 * that it can be unchecked. The value is the text of the policy form (`*` or one name to a line).
 */
const ModelChoice: React.FC<{ value: string[]; choices: readonly Choice[]; onChange: (value: string[]) => void }> = ({ value, choices, onChange }) => {
  const { t } = useTranslation()
  const name = useId()
  const all = value.includes('*')
  const known = new Set(choices.map((choice) => choice.id))
  const stale = value.filter((id) => id !== '*' && !known.has(id))
  const toggle = (id: string) => onChange(value.includes(id) ? value.filter((one) => one !== id) : [...value.filter((one) => one !== '*'), id])
  return (
    <div className={styles.choice}>
      <label className={styles.radio}>
        <input type="radio" name={name} checked={all} onChange={() => onChange(['*'])} /> {t('admin.policy.models.all')}
      </label>
      <label className={styles.radio}>
        <input type="radio" name={name} checked={!all} onChange={() => onChange(value.filter((id) => id !== '*'))} /> {t('admin.policy.models.some')}
      </label>
      {!all && (
        <ul className={styles.list} aria-label={t('admin.policy.models.label')}>
          {choices.map((choice) => (
            <li key={choice.id}>
              <label className={styles.item}>
                <input type="checkbox" checked={value.includes(choice.id)} onChange={() => toggle(choice.id)} />
                <span className={styles.itemText}>
                  <span className="ui-text-ellipsis">{choice.label}{choice.set && <span className={styles.tag}>{t('admin.policy.models.set')}</span>}</span>
                  <span className={`ui-text-ellipsis ${styles.meta}`}>{choice.meta}</span>
                </span>
              </label>
            </li>
          ))}
          {stale.map((id) => (
            <li key={id}>
              <label className={styles.item}>
                <input type="checkbox" checked onChange={() => toggle(id)} />
                <span className={styles.itemText}>
                  <span className="ui-text-ellipsis">{id}</span>
                  <span className={`ui-text-ellipsis ${styles.meta}`}>{t('admin.policy.models.missing')}</span>
                </span>
              </label>
            </li>
          ))}
          {choices.length === 0 && stale.length === 0 && <li className={styles.meta}>{t('admin.policy.models.none')}</li>}
        </ul>
      )}
    </div>
  )
}

export default ModelChoice
