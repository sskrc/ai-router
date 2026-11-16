import { createElement } from 'react'
import { useTranslation } from 'react-i18next'
import { Building2, Globe, Monitor } from 'lucide-react'
import { iconOfKind } from './catalog'
import type { Reach } from './catalog'
import styles from './KindMark.module.css'

/** The icon of a kind at `size`: made as an element, so no component is chosen while one renders. */
export const KindMark: React.FC<{ service: string; size?: number }> = ({ service, size = 18 }) => createElement(iconOfKind(service), { size, 'aria-hidden': 'true' })

const PLACE_ICONS: Record<Reach, React.ComponentType<{ size?: number; 'aria-hidden'?: boolean | 'true' }>> = {
  this_machine: Monitor,
  other_node: Building2,
  hosted_api: Globe,
}

/** One place, as a small tag: this machine, another machine of the network, an outside service. */
export const PlaceTag: React.FC<{ place: Reach }> = ({ place }) => {
  const { t } = useTranslation()
  const Icon = PLACE_ICONS[place]
  return (
    <span className={`${styles.place} ${styles[place]}`} title={t(`admin.kinds.places.${place}.meta`)}>
      <Icon size={12} aria-hidden="true" />
      {t(`admin.kinds.places.${place}.label`)}
    </span>
  )
}

/** The places a kind usually runs in. */
export const KindPlaces: React.FC<{ places: readonly Reach[] }> = ({ places }) => (
  <span className={styles.places}>
    {places.map((place) => <PlaceTag key={place} place={place} />)}
  </span>
)
