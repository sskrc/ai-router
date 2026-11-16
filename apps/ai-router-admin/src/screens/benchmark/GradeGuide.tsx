import { useTranslation } from 'react-i18next'
import { GRADES, GRADE_SCALES, UNIT_AFTER, limitNumber, limitOf } from './grades'
import GradeBadge from './GradeBadge'
import styles from './GradeGuide.module.css'

/**
 * What the steps mean, per kind: how fast is A and how slow is D. The limits are the router's
 * (`router/src/benchmark/grades.rs`; `grades.test.ts` holds this table to it).
 */
const GradeGuide: React.FC<{ id: string }> = ({ id }) => {
  const { t } = useTranslation()
  return (
    <div id={id} className={`panel ${styles.guide}`}>
      <p className={styles.lead}>{t('admin.benchmark.guide.lead')}</p>
      <div className={styles.scroll}>
        <table className={styles.table}>
          <caption className={styles.caption}>{t('admin.benchmark.guide.caption')}</caption>
          <thead>
            <tr>
              <th scope="col">{t('admin.benchmark.guide.kind')}</th>
              {GRADES.map((grade) => (
                <th key={grade} scope="col"><GradeBadge kind={grade} /></th>
              ))}
            </tr>
          </thead>
          <tbody>
            {GRADE_SCALES.map((scale) => (
              <tr key={scale.kind}>
                <th scope="row">
                  <span className={styles.kind}>{t(`admin.benchmark.guide.kinds.${scale.kind}.label`)}</span>
                  <span className={styles.what}>{t(`admin.benchmark.guide.kinds.${scale.kind}.what`)}</span>
                </th>
                {GRADES.map((grade) => {
                  const { limit, relation } = limitOf(scale, grade)
                  return <td key={grade}>{t(`admin.benchmark.guide.${relation}`, { value: `${limitNumber(limit)}${UNIT_AFTER[scale.metric] ?? ''}` })}</td>
                })}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className={styles.note}>{t('admin.benchmark.guide.ungraded')}</p>
      <p className={styles.note}>{t('admin.benchmark.guide.hint')}</p>
    </div>
  )
}

export default GradeGuide
