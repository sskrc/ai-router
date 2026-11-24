import { useId } from 'react'
import { useTranslation } from 'react-i18next'
import RowField from '../../components/RowField'
import SelectMenu from '../../components/SelectMenu'
import type { SelectMenuOption } from '../../components/SelectMenu'
import { CLASSES, SERVICE_KINDS } from '../../api/types'
import ModelChoice from './ModelChoice'
import type { Choice } from './ModelChoice'
import type { LeaseClass, ServiceKind } from '../../api/types'
import { listOf } from './policyForm'
import type { FieldProblem, PolicyDraft, PolicyField } from './policyForm'
import styles from './PolicyFields.module.css'

type Problems = Partial<Record<PolicyField, FieldProblem>>

/**
 * A token's policy (ai-router-2026-11-01.md section 5) as a form: what it may
 * use, how urgent its calls may be and how many at once, and whether it may ask for jobs and have results remembered. The router checks it again; the
 * fields that cannot be read at all are marked here, each with its own
 * sentence.
 */
const PolicyFields: React.FC<{ draft: PolicyDraft; onChange: (draft: PolicyDraft) => void; problems: Problems; choices?: readonly Choice[] }> = ({ draft, onChange, problems, choices }) => {
  const { t } = useTranslation()
  const prefix = useId()
  const id = (name: string) => `${prefix}-${name}`
  const set = (patch: Partial<PolicyDraft>) => onChange({ ...draft, ...patch })
  const classOptions: SelectMenuOption<LeaseClass>[] = CLASSES.map((value) => ({ value, label: t(`admin.policy.classes.${value}.label`), meta: t(`admin.policy.classes.${value}.meta`) }))
  const problemText = (field: PolicyField) => (problems[field] ? <span className={styles.problem} role="alert">{t(`admin.policy.problems.${problems[field]}`)}</span> : undefined)
  const toggleService = (kind: ServiceKind) => set({ services: draft.services.includes(kind) ? draft.services.filter((one) => one !== kind) : [...draft.services, kind] })
  const number = (field: 'ratePerMinute') => (
    <input id={id(field)} type="text" inputMode="decimal" className="ui-input" value={draft[field]} aria-invalid={problems[field] ? true : undefined} onChange={(event) => set({ [field]: event.target.value })} />
  )
  const concurrency = (cls: LeaseClass) => (
    <RowField label={t(`admin.policy.classes.${cls}.label`)} htmlFor={id(`c-${cls}`)} hint={problemText(`concurrency.${cls}`)}>
      <input id={id(`c-${cls}`)} type="text" inputMode="numeric" className="ui-input" value={draft.concurrency[cls]} aria-invalid={problems[`concurrency.${cls}`] ? true : undefined}
        onChange={(event) => set({ concurrency: { ...draft.concurrency, [cls]: event.target.value } })} />
    </RowField>
  )

  return (
    <div className={styles.form}>
      <section className={styles.section} aria-labelledby={id('access')}>
        <h3 id={id('access')} className={styles.heading}>{t('admin.policy.sections.access')}</h3>
        <div className={styles.grid}>
          <RowField wide label={t('admin.policy.models.label')} htmlFor={choices ? undefined : id('models')} hint={t('admin.policy.models.hint')}>
            {choices ? (
              <ModelChoice value={listOf(draft.models)} choices={choices} onChange={(value) => set({ models: value.join('\n') })} />
            ) : (
              <textarea id={id('models')} className={`ui-input ${styles.lines}`} rows={3} spellCheck={false} placeholder="*" value={draft.models} onChange={(event) => set({ models: event.target.value })} />
            )}
          </RowField>
          <RowField wide label={t('admin.policy.services.label')} hint={t('admin.policy.services.hint')}>
            <div className={styles.checks} role="group" aria-label={t('admin.policy.services.label')}>
              {SERVICE_KINDS.map((kind) => (
                <label key={kind} className={styles.check}>
                  <input type="checkbox" checked={draft.services.includes(kind)} onChange={() => toggleService(kind)} />
                  {t(`admin.policy.services.kinds.${kind}`)}
                </label>
              ))}
            </div>
          </RowField>
          <RowField wide label={t('admin.policy.external.label')} hint={t('admin.policy.external.hint')}>
            <label className={styles.check}>
              <input type="checkbox" checked={draft.externalProviders} onChange={(event) => set({ externalProviders: event.target.checked })} />
              {t('admin.policy.external.on')}
            </label>
          </RowField>
          <RowField wide label={t('admin.policy.admin.label')} hint={t('admin.policy.admin.hint')}>
            <label className={styles.check}>
              <input type="checkbox" checked={draft.admin} onChange={(event) => set({ admin: event.target.checked })} />
              {t('admin.policy.admin.on')}
            </label>
          </RowField>
        </div>
      </section>

      <section className={styles.section} aria-labelledby={id('urgency')}>
        <h3 id={id('urgency')} className={styles.heading}>{t('admin.policy.sections.urgency')}</h3>
        <div className={styles.grid}>
          <RowField label={t('admin.policy.maxClass.label')} htmlFor={id('max')} hint={t('admin.policy.maxClass.hint')}>
            <SelectMenu id={id('max')} value={draft.maxClass} options={classOptions} onChange={(maxClass) => set({ maxClass })} />
          </RowField>
          <RowField label={t('admin.policy.defaultClass.label')} htmlFor={id('default')} hint={problemText('defaultClass') ?? t('admin.policy.defaultClass.hint')}>
            <SelectMenu id={id('default')} value={draft.defaultClass} options={classOptions} onChange={(defaultClass) => set({ defaultClass })} />
          </RowField>
        </div>
        <p className={styles.note}>{t('admin.policy.concurrency.hint')}</p>
        <div className={styles.grid3}>
          {CLASSES.map(concurrency)}
        </div>
        <div className={styles.grid}>
          <RowField label={t('admin.policy.rate.label')} htmlFor={id('ratePerMinute')} hint={problemText('ratePerMinute') ?? t('admin.policy.rate.hint')}>{number('ratePerMinute')}</RowField>
        </div>
      </section>

      <section className={styles.section} aria-labelledby={id('work')}>
        <h3 id={id('work')} className={styles.heading}>{t('admin.policy.sections.work')}</h3>
        <div className={styles.grid}>
          <RowField wide label={t('admin.policy.jobs.label')} hint={t('admin.policy.jobs.hint')}>
            <label className={styles.check}>
              <input type="checkbox" checked={draft.jobs} onChange={(event) => set({ jobs: event.target.checked })} />
              {t('admin.policy.jobs.on')}
            </label>
          </RowField>
          <RowField wide label={t('admin.policy.memo.label')} hint={t('admin.policy.memo.hint')}>
            <label className={styles.check}>
              <input type="checkbox" checked={draft.memo} onChange={(event) => set({ memo: event.target.checked })} />
              {t('admin.policy.memo.on')}
            </label>
          </RowField>
        </div>
      </section>
    </div>
  )
}

export default PolicyFields
